use crate::{docker, manager::Shared};
use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Path, State, rejection::JsonRejection},
    http::{StatusCode, Uri, header},
    response::{
        IntoResponse, Response, Sse,
        sse::{Event, KeepAlive},
    },
    routing::{get, post},
};
use futures_util::stream;
use serde_json::{Value, json};
use std::{convert::Infallible, time::Duration};

#[cfg(feature = "test-role")]
static WEB: include_dir::Dir<'_> = include_dir::include_dir!("$CARGO_MANIFEST_DIR/build/test-web");
#[cfg(all(feature = "test-pair", not(feature = "test-role")))]
static WEB: include_dir::Dir<'_> = include_dir::include_dir!("$CARGO_MANIFEST_DIR/build/pair-web");
#[cfg(not(any(feature = "test-role", feature = "test-pair")))]
static WEB: include_dir::Dir<'_> = include_dir::include_dir!("$CARGO_MANIFEST_DIR/frontend/dist");

#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String);
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.0,
            Json(json!({"error":{"code":self.0.as_u16(),"message":self.1}})),
        )
            .into_response()
    }
}
impl From<anyhow::Error> for ApiError {
    fn from(error: anyhow::Error) -> Self {
        if let Some(failure) = error.downcast_ref::<crate::framework::Failure>() {
            return Self(failure.status(), failure.message.clone());
        }
        Self(StatusCode::INTERNAL_SERVER_ERROR, format!("{error:#}"))
    }
}

pub fn router(manager: Shared) -> Router {
    let mut app = Router::new()
        .route(
            "/healthz",
            get(|| async { Json(json!({"status":"ok","version":env!("CARGO_PKG_VERSION")})) }),
        )
        .route(
            "/api/descriptions",
            get(|| async { Json(crate::descriptions::catalog()) }),
        )
        .route("/api/protocols/{role_id}/description", get(description))
        .route("/api/protocols", get(protocols))
        .route(
            "/api/roles/{role_id}/invoke",
            post(invoke_role).layer(DefaultBodyLimit::max(crate::limits::MAX_SUBMISSION_BYTES)),
        )
        .route("/api/roles/{role_id}/logs", get(role_logs))
        .route("/api/protocols/{role_id}/schema", get(schema))
        .route("/api/environment", get(environment))
        .route("/api/assets", get(assets))
        .merge(crate::shared::tls::routes());
    let mut mounted = std::collections::HashSet::new();
    for module in crate::protocols::MODULES {
        if mounted.insert(module.entry.protocol)
            && let Some(routes) = module.protocol.routes
        {
            app = app.merge(routes());
        }
    }
    app.fallback(static_file)
        .layer(axum::extract::DefaultBodyLimit::max(512 * 1024))
        .with_state(manager)
}

fn protocol_catalog_rows(
    manager: &crate::manager::Manager,
    data: &crate::manager::Data,
    image_errors: &std::collections::HashMap<&'static str, String>,
) -> Vec<Value> {
    let mut rows = Vec::new();
    for module in crate::protocols::MODULES {
        let entry = module.entry;
        let image_error = image_errors.get(entry.role_id).map(String::as_str);
        let mut row = json!({
            "role_id":entry.role_id, "protocol":entry.protocol,"role":entry.role,
            "page":module.page, "name":entry.name, "implementation":module.manifest.implementation,
            "version":env!("CARGO_PKG_VERSION"),
            "available":true, "status":"ready","error":null,"workspace":null,"session_id":manager.session_id
        });
        if let Some(details) = module.details {
            if let Value::Object(extra) = details(manager, data, image_error) {
                row.as_object_mut().unwrap().extend(extra);
            }
        } else if module.image().is_some()
            && let Some(error) = data
                .config_error
                .as_deref()
                .or(data.docker_error.as_deref())
                .or(image_error)
        {
            row["available"] = json!(false);
            row["status"] = json!("unavailable");
            row["error"] = json!(error);
        }
        if module.image().is_some() {
            row["image"] = json!(manager.settings.image_for(entry.role_id));
        }
        rows.push(row);
    }
    rows
}

async fn protocols(State(manager): State<Shared>) -> Json<Value> {
    let image_errors = manager.cached_image_errors().await;
    let data = manager.data.lock().await;
    Json(Value::Array(protocol_catalog_rows(
        &manager,
        &data,
        &image_errors,
    )))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RoleInvocation {
    operation: String,
    input: Value,
}

async fn invoke_role(
    State(manager): State<Shared>,
    Path(id): Path<String>,
    body: Result<Json<RoleInvocation>, JsonRejection>,
) -> (StatusCode, Json<Value>) {
    let Some(module) = crate::protocols::published_module(&id) else {
        return invocation_error(
            StatusCode::NOT_FOUND,
            "before_dispatch",
            "unknown_role",
            "protocol role not implemented",
        );
    };
    let Json(request) = match body {
        Ok(request) => request,
        Err(error) => {
            let status = error.status();
            let code = if status == StatusCode::PAYLOAD_TOO_LARGE {
                "input_too_large"
            } else {
                "invalid_request"
            };
            return invocation_error(status, "before_dispatch", code, &error.body_text());
        }
    };
    if request.operation.trim().is_empty() {
        return invocation_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "before_dispatch",
            "invalid_operation",
            "operation must not be empty",
        );
    }
    finish_invocation(tokio::spawn(async move {
        (module.invoke)(manager, module.entry, request.operation, request.input).await
    }))
    .await
}

fn invocation_error(
    status: StatusCode,
    category: &'static str,
    code: &'static str,
    message: &str,
) -> (StatusCode, Json<Value>) {
    (
        status,
        Json(json!({"kind":"error","category":category,"code":code,"message":message})),
    )
}

async fn finish_invocation(
    invocation: tokio::task::JoinHandle<Value>,
) -> (StatusCode, Json<Value>) {
    match invocation.await {
        Ok(reply)
            if matches!(
                reply["kind"].as_str(),
                Some("result" | "rejected" | "accepted")
            ) && reply.get("data").is_some() =>
        {
            (StatusCode::OK, Json(reply))
        }
        Ok(_) => invocation_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "invocation",
            "invalid_module_reply",
            "模块返回无效，无法确认调用结果。",
        ),
        Err(_) => invocation_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "invocation",
            "module_interrupted",
            "模块调用中断，无法确认调用结果。",
        ),
    }
}

async fn description(
    State(manager): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let module = role_module(&id)?;
    let mut description = (module.describe)(manager, module.entry).await?;
    if let Some(schema) = module.config_schema() {
        description["configuration"]["schema"] = schema;
    }
    Ok(Json(description))
}

fn role_module(id: &str) -> Result<&'static crate::protocols::ProtocolRoleModule, ApiError> {
    crate::protocols::published_module(id).ok_or_else(|| {
        ApiError(
            StatusCode::NOT_FOUND,
            "protocol role not implemented".into(),
        )
    })
}

async fn schema(Path(id): Path<String>) -> Result<Json<Value>, ApiError> {
    let module = role_module(&id)?;
    module
        .config_schema()
        .map(Json)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "no schema".into()))
}

pub async fn image_inventory(settings: &crate::storage::Settings) -> Value {
    let mut images = serde_json::Map::new();
    for runtime in crate::protocols::runtime_images().values() {
        let first = runtime.roles[0];
        let image = settings.image_for(first);
        let id = docker::prepare_runtime(image, &runtime.roles).await.ok();
        for &role in &runtime.roles {
            images.insert(
                role.into(),
                json!({"image":image,"available":id.is_some(),"image_id":id}),
            );
        }
    }
    Value::Object(images)
}

async fn environment(State(manager): State<Shared>) -> Json<Value> {
    let images = image_inventory(&manager.settings).await;
    let data = manager.data.lock().await;
    Json(json!({
        "docker_available":data.docker_error.is_none(),
        "docker_version":data.docker_version,
        "error":data.docker_error,
        "config_error":data.config_error,
        "kernel":std::fs::read_to_string("/proc/sys/kernel/osrelease").ok().map(|value| value.trim().to_owned()),
        "images":images,
        "config_path":manager.settings.config,
        "deployment_id":data.doc.deployment_id
    }))
}

async fn assets(State(manager): State<Shared>) -> Json<Value> {
    Json(json!({"roles":image_inventory(&manager.settings).await}))
}
async fn role_logs(
    State(manager): State<Shared>,
    Path(role): Path<String>,
) -> Result<Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let module = role_module(&role)?;
    let Some(read_logs) = module.logs else {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            "logs are unavailable for this role".into(),
        ));
    };
    let entry = module.entry;
    let initial = read_logs(manager.clone(), entry).await?;
    let events = stream::unfold(
        (manager, entry, read_logs, Some(initial), None::<Value>),
        |(manager, entry, read_logs, pending, mut previous)| async move {
            if let Some(frame) = pending {
                let event = Event::default()
                    .event("logs")
                    .json_data(&frame)
                    .expect("serializable log event");
                return Some((Ok(event), (manager, entry, read_logs, None, Some(frame))));
            }
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                let frame = match read_logs(manager.clone(), entry).await {
                    Ok(value) => value,
                    Err(error) => {
                        json!({"lines":[format!("logs unavailable: {}", error.1)],"source":"docker"})
                    }
                };
                if previous.as_ref() != Some(&frame) {
                    let event = Event::default()
                        .event("logs")
                        .json_data(&frame)
                        .expect("serializable log event");
                    previous = Some(frame);
                    return Some((Ok(event), (manager, entry, read_logs, None, previous)));
                }
            }
        },
    );
    Ok(Sse::new(events).keep_alive(KeepAlive::new().interval(Duration::from_secs(10))))
}

async fn static_file(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path == "api" || path.starts_with("api/") {
        return ApiError(StatusCode::NOT_FOUND, "API route not found".into()).into_response();
    }
    if let Some(file) = WEB.get_file(if path.is_empty() { "index.html" } else { path }) {
        return Response::builder()
            .header(
                header::CONTENT_TYPE,
                mime_guess::from_path(file.path())
                    .first_or_octet_stream()
                    .as_ref(),
            )
            .body(Body::from(file.contents()))
            .expect("static response");
    }
    if !path.contains('.')
        && let Some(index) = WEB.get_file("index.html")
    {
        return Response::builder()
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .body(Body::from(index.contents()))
            .expect("index response");
    }
    StatusCode::NOT_FOUND.into_response()
}

#[cfg(test)]
mod invocation_tests {
    use super::*;

    #[tokio::test]
    async fn accepted_is_preserved_without_waiting_for_a_task_result() {
        let (status, Json(reply)) = finish_invocation(tokio::spawn(async {
            json!({"kind":"accepted","data":{"task_type":"send"}})
        }))
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            reply,
            json!({"kind":"accepted","data":{"task_type":"send"}})
        );
    }

    #[tokio::test]
    async fn a_panicked_handler_has_an_unknown_outcome_and_is_not_retried() {
        let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let calls = count.clone();
        let (status, Json(reply)) = finish_invocation(tokio::spawn(async move {
            calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            panic!("test module panic");
        }))
        .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(reply["category"], "invocation");
        assert_eq!(reply["code"], "module_interrupted");
        assert_eq!(count.load(std::sync::atomic::Ordering::Relaxed), 1);
    }

    #[test]
    fn api_error_uses_structured_failures_not_substring_matching() {
        use crate::framework::Failure;
        assert_eq!(
            ApiError::from(Failure::not_found("missing")).0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            ApiError::from(Failure::conflict("in progress")).0,
            StatusCode::CONFLICT
        );
        assert_eq!(
            ApiError::from(Failure::invalid_input("bad field")).0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            ApiError::from(Failure::busy()).1,
            crate::framework::error::BUSY_MESSAGE
        );
        assert_eq!(
            ApiError::from(anyhow::anyhow!(
                "internal invalid expected already not found"
            ))
            .0,
            StatusCode::INTERNAL_SERVER_ERROR
        );
    }
}

#[cfg(test)]
mod role_tests {
    use super::*;

    #[tokio::test]
    async fn schemas_are_available_only_for_published_role_ids() {
        for entry in crate::protocols::MODULES
            .iter()
            .filter(|module| module.schema.is_some())
            .map(|module| module.entry)
        {
            let Json(schema) = super::schema(Path(entry.role_id.into())).await.unwrap();
            assert_eq!(schema["role_id"], entry.role_id);
            assert_eq!(schema["protocol"], entry.protocol);
            assert_eq!(schema["role"], json!(entry.role));
        }
        for id in [
            "http",
            "dns-server",
            "mqtt-broker",
            "telnet-server",
            "iec104-server",
            "mqtt-sn-gateway",
            "rtp-receiver",
            "rtcp-receiver",
            "dlt645-meter",
            "iec101-slave",
            "vxlan-arp-responder",
            "arp-client",
            "custom-ethernet-responder",
            "igmp-member",
            "mpls-icmp-echo-responder",
            "profinet-target",
        ] {
            assert_eq!(
                super::schema(Path(id.into())).await.unwrap_err().0,
                StatusCode::NOT_FOUND,
                "{id}"
            );
        }
    }

    #[tokio::test]
    async fn catalog_rows_expose_manifest_implementation() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&dir).unwrap();
        let settings = crate::storage::Settings {
            config: dir.join("instances.json"),
            data: dir.clone(),
            listen: "127.0.0.1:0".into(),
            images: crate::protocols::MODULES
                .iter()
                .filter_map(|m| {
                    m.image()
                        .map(|(_, default)| (m.entry.role_id, default.into()))
                })
                .collect(),
        };
        let manager = crate::manager::Manager::new(settings);
        let data = manager.data.lock().await;
        let rows = protocol_catalog_rows(&manager, &data, &std::collections::HashMap::new());
        assert_eq!(rows.len(), crate::protocols::MODULES.len());
        for (row, module) in rows.iter().zip(crate::protocols::MODULES) {
            assert_eq!(row["role_id"], module.entry.role_id);
            assert_eq!(row["implementation"], json!(module.manifest.implementation));
            if module.manifest.implementation.is_some() {
                let text = row["implementation"].as_str().unwrap();
                assert!(!text.is_empty() && text == text.trim());
            } else {
                assert!(row["implementation"].is_null());
            }
        }
        drop(data);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
