#[cfg(test)]
#[path = "../../../../../protocols/http/http_client/worker/execute.rs"]
mod execute;
#[path = "../../../../../protocols/http/http_client/worker/request.rs"]
mod request;
pub mod workspace;
use crate::limits::MAX_SUBMISSION_BYTES;
use request::*;
use serde::{Deserialize, Serialize};
use std::time::Duration;
#[cfg(test)]
use {execute::*, reqwest::Client};
pub fn initialize(
    settings: &crate::storage::Settings,
    deployment: &str,
) -> std::sync::Arc<workspace::Workspace> {
    workspace::Workspace::for_deployment(
        &settings.data,
        deployment.into(),
        settings.image_for(MODULE.entry.role_id).into(),
    )
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoleInput {
    method: String,
    base_url: String,
    relative_url: String,
    headers: Vec<Header>,
    body: String,
    timeout_ms: u32,
    count: u16,
    interval_ms: u32,
}

pub fn from_role_input(input: serde_json::Value) -> Result<Form, InputError> {
    let input: RoleInput = serde_json::from_value(input).map_err(|_| InputError {
        field: "input",
        message: "请求字段缺失或格式错误。",
    })?;
    let invalid = || InputError {
        field: "url",
        message: "基址必须是 HTTP(S) 源地址；相对 URL 必须以单个斜杠开头。",
    };
    let (scheme, authority) = input.base_url.split_once("://").ok_or_else(invalid)?;
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        || authority.is_empty()
        || authority.contains(['/', '?', '#', '\\', '@'])
        || !input.relative_url.starts_with('/')
        || input.relative_url.starts_with("//")
        || input.relative_url.contains(['#', '\\'])
    {
        return Err(invalid());
    }
    let form = Form {
        method: input.method,
        url: input.base_url + &input.relative_url,
        headers: input.headers,
        body: input.body,
        timeout_ms: input.timeout_ms,
        count: input.count,
        interval_ms: input.interval_ms,
    };
    form.validate()?;
    Ok(form)
}

pub fn limits() -> serde_json::Value {
    serde_json::json!({
        "methods": HTTP_METHODS, "url_bytes": MAX_URL, "body_bytes": MAX_BODY,
        "header_count": MAX_HEADERS, "header_bytes": MAX_HEADERS_BYTES,
        "max_count": MAX_COUNT, "max_interval_ms": MAX_INTERVAL, "max_timeout_ms": MAX_TIMEOUT,
        "submission_bytes": MAX_SUBMISSION_BYTES
    })
}

pub fn schema() -> serde_json::Value {
    serde_json::json!({
        "type":"object", "additionalProperties":false, "limits":limits(),
        "required":["method","base_url","relative_url","headers","body","timeout_ms","count","interval_ms"],
        "properties":{
            "method":{"type":"string","enum":HTTP_METHODS},
            "base_url":{"type":"string","format":"uri","pattern":"^[Hh][Tt][Tt][Pp][Ss]?://[^/?#@\\\\]+$"},
            "relative_url":{"type":"string","pattern":"^/(?!/)[^#\\\\]*$"},
            "headers":{"type":"array","maxItems":MAX_HEADERS,"totalUtf8Bytes":MAX_HEADERS_BYTES,
                "items":{"type":"object","additionalProperties":false,"required":["name","value"],
                    "properties":{"name":{"type":"string"},"value":{"type":"string"}}}},
            "body":{"type":"string","maxUtf8Bytes":MAX_BODY},
            "timeout_ms":{"type":"integer","minimum":1,"maximum":MAX_TIMEOUT},
            "count":{"type":"integer","minimum":1,"maximum":MAX_COUNT},
            "interval_ms":{"type":"integer","minimum":0,"maximum":MAX_INTERVAL}
        }
    })
}

impl Form {
    fn remembered(&self) -> Self {
        let mut form = self.clone();
        for header in &mut form.headers {
            if secret_header(&header.name) {
                header.value.clear();
            }
        }
        form
    }
}
fn form_file() -> &'static str {
    &MANIFEST.state_files["last_form"]
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SavedForm {
    version: u8,
    form: Form,
}

fn read_form(path: &std::path::Path) -> std::io::Result<Option<Form>> {
    use std::io::{Error, ErrorKind, Read};
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take((MAX_SUBMISSION_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_SUBMISSION_BYTES {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "saved HTTP form exceeded size limit",
        ));
    }
    let saved: SavedForm = serde_json::from_slice(&bytes).map_err(Error::other)?;
    if saved.version != 1 || saved.form.validate().is_err() {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "invalid saved HTTP form",
        ));
    }
    Ok(Some(saved.form.remembered()))
}

fn save_form(
    path: &std::path::Path,
    form: Form,
    sync_directory: impl FnOnce(&std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<bool> {
    crate::storage::write_private_json(path, &SavedForm { version: 1, form }, sync_directory)
}

use crate::framework::registry::Manifest;
use crate::framework::registry::{Entry, Kind, ProtocolRoleModule};
use crate::{api::ApiError, manager::Shared};
use serde_json::{Value, json};
use std::sync::LazyLock;

static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::parse(include_str!(
        "../../../../../protocols/http/http_client/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/http/http_client/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "http_client",
        protocol: "http",
        role: Kind::Client,
        name: "HTTP Client",
    },
    page: "http_client",
    service: None,
    init: Some(|settings, deployment| Box::new(initialize(settings, deployment))),
    stop_all: Some(|deployment| {
        Box::pin(async move { workspace::clear_workers(&deployment).await })
    }),
    logs: None,
    details: Some(details),
    schema: Some(schema),
    invoke: invoke_http_client,
    describe,
};
fn workspace(manager: &crate::manager::Manager) -> &std::sync::Arc<workspace::Workspace> {
    manager.role_state::<std::sync::Arc<workspace::Workspace>>()
}
pub(crate) fn invoke_http_client(
    manager: Shared,
    entry: crate::protocols::Entry,
    operation: String,
    input: Value,
) -> futures_util::future::BoxFuture<'static, Value> {
    Box::pin(async move {
        if operation == "send" {
            if crate::manager::Manager::writable(&*manager.data.lock().await).is_err() {
                return json!({"kind":"rejected","data":{
                    "code":"configuration_unavailable","message":"当前部署配置不可用。"
                }});
            }
            let form = match from_role_input(input) {
                Ok(form) => form,
                Err(error) => {
                    return json!({"kind":"rejected","data":{
                        "code":"invalid_input","field":error.field,"message":error.message
                    }});
                }
            };
            return match workspace(&manager).submit(form).await {
                Ok(durability_unconfirmed) => json!({"kind":"accepted","data":{
                    "task_type":"send","durability_unconfirmed":durability_unconfirmed
                }}),
                Err(error) => json!({"kind":"rejected","data":{
                    "code":error.code,"message":error.message
                }}),
            };
        }
        if operation == "stop" && input.is_null() {
            return if workspace(&manager).stop_current().await {
                json!({"kind":"result","data":{"task_type":"send","stopping":true}})
            } else {
                json!({"kind":"rejected","data":{
                    "code":"idle","message":"没有正在执行的 HTTP Client 请求。"
                }})
            };
        }
        if operation != "status" || !input.is_null() {
            return json!({"kind":"rejected","data":{
                "message":"unsupported operation or invalid input"
            }});
        }
        let image_errors = manager.cached_image_errors().await;
        let mut data = workspace(&manager).snapshot(&manager.session_id).await;
        data["role_id"] = json!(entry.role_id);
        let d = manager.data.lock().await;
        let info = details(
            &manager,
            &d,
            image_errors.get(entry.role_id).map(String::as_str),
        );
        data["status"] = info["status"].clone();
        data["error"] = info["error"].clone();
        json!({"kind":"result","data":data})
    })
}

fn details(
    manager: &crate::manager::Manager,
    data: &crate::manager::Data,
    image_error: Option<&str>,
) -> Value {
    let error = data
        .config_error
        .as_deref()
        .or(data.docker_error.as_deref())
        .or(image_error);
    let status = workspace(manager).protocol_status();
    json!({"implementation":"独立 HTTP/HTTPS 请求容器","status":if status=="ready" && error.is_some() {"environment-unavailable"}else{status},"available":error.is_none(),"error":error})
}
pub(crate) fn describe(
    manager: Shared,
    entry: crate::protocols::Entry,
) -> futures_util::future::BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(async move {
        let id = entry.role_id.to_owned();
        let state = workspace(&manager).snapshot(&manager.session_id).await;
        Ok(json!({
            "schema_version":1,
            "manager_version":env!("CARGO_PKG_VERSION"),
            "language":"zh-CN",
            "role_id":entry.role_id,
            "protocol":entry.protocol,
            "role":entry.role,
            "name":entry.name,
            "sections":crate::descriptions::sections(entry.role_id),
            "workspace":null,
            "configuration":{"saved":state["last_form"],"applied":null},
            "request_state":state,
            "commands":{
                "describe":["plabctl","describe",id],
                "invoke":["plabctl","invoke",id,"--input","request.json"]
            },
            "requests":{
                "status":{"operation":"status","input":null},
                "stop":{"operation":"stop","input":null},
                "send":{"operation":"send","input":{
                    "method":"GET",
                    "base_url":"http://127.0.0.1:18090",
                    "relative_url":"/ok",
                    "headers":[],
                    "body":"",
                    "timeout_ms":10000,
                    "count":1,
                    "interval_ms":0
                }}
            },
            "notes":["一次提交使用一个独立容器。提交成功后按任务类型读取状态；停止只作用于当前发送任务。"]
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    pub(super) fn form(url: String) -> Form {
        Form {
            method: "GET".into(),
            url,
            headers: vec![],
            body: String::new(),
            timeout_ms: 1000,
            count: 1,
            interval_ms: 0,
        }
    }

    #[test]
    fn requires_an_explicit_http_authority() {
        for invalid in [
            "http:localhost/path",
            "http:/localhost/path",
            "http:/localhost/path://name",
            "http:///localhost/path",
            "http://local\thost/path",
            "http://localhost/a b",
            "http://localhost\\path",
            "http://@localhost/path",
            "http://localhost/path#",
        ] {
            assert_eq!(
                form(invalid.into()).validate().err().unwrap().field,
                "url",
                "{invalid}"
            );
        }
        for valid in ["HTTP://localhost", "https://[::1]:8443/a%20b?user=a@b"] {
            assert!(form(valid.into()).validate().is_ok(), "{valid}");
        }
    }

    #[test]
    fn input_size_is_decoded_utf8_and_envelope_fits() {
        let mut good = form(format!("http://localhost/{}", "u".repeat(MAX_URL - 17)));
        good.body = "\u{1}".repeat(MAX_BODY);
        good.headers = vec![Header {
            name: "X-Data".into(),
            value: "\t".repeat(MAX_HEADERS_BYTES - 6),
        }];
        let bytes = serde_json::to_vec(&good).unwrap();
        assert!(bytes.len() > 512 * 1024 && bytes.len() < MAX_SUBMISSION_BYTES);
        let good = serde_json::from_slice::<Form>(&bytes).unwrap();
        assert!(good.validate().is_ok());
        for (field, bad) in [
            (
                "url",
                Form {
                    url: format!("{}x", good.url),
                    ..good.clone()
                },
            ),
            (
                "headers",
                Form {
                    headers: vec![Header {
                        name: "Content-Length".into(),
                        value: "0".into(),
                    }],
                    ..good.clone()
                },
            ),
            (
                "body",
                Form {
                    body: format!("{}x", good.body),
                    ..good.clone()
                },
            ),
            (
                "timeout_ms",
                Form {
                    timeout_ms: 0,
                    ..good.clone()
                },
            ),
            (
                "count",
                Form {
                    count: MAX_COUNT + 1,
                    ..good.clone()
                },
            ),
            (
                "interval_ms",
                Form {
                    interval_ms: MAX_INTERVAL + 1,
                    ..good.clone()
                },
            ),
        ] {
            assert_eq!(bad.validate().err().unwrap().field, field);
        }
    }

    #[tokio::test]
    async fn encoded_body_limit_overrides_the_management_default() {
        use axum::{Json, Router, extract::DefaultBodyLimit, routing::post};
        let route = post(|Json(form): Json<Form>| async move {
            assert!(form.validate().is_ok());
        })
        .layer(DefaultBodyLimit::max(MAX_SUBMISSION_BYTES));
        let app = Router::new()
            .route("/", route)
            .layer(DefaultBodyLimit::max(512 * 1024));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = transport().unwrap();
        let mut input = form(url.clone());
        input.body = "\u{1}".repeat(MAX_BODY);
        assert!(
            client
                .post(&url)
                .json(&input)
                .send()
                .await
                .unwrap()
                .status()
                .is_success()
        );
        input.body = "\u{1}".repeat(MAX_BODY * 2);
        assert_eq!(
            client.post(url).json(&input).send().await.unwrap().status(),
            413
        );
        server.abort();
    }

    #[tokio::test]
    async fn verifies_lab_tls_and_rejects_unmatched_names() {
        use std::process::Stdio;
        use tokio::io::{AsyncBufReadExt, BufReader};
        let fixture = r#"
import http.server, ssl, sys

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'tls-ok')

server = http.server.HTTPServer(('127.0.0.1', 0), Handler)
ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
ctx.load_cert_chain(sys.argv[1], sys.argv[2])
server.socket = ctx.wrap_socket(server.socket, server_side=True)
print(server.server_port, flush=True)
server.serve_forever()
"#;
        let mut server = tokio::process::Command::new("python3")
            .args([
                "-c",
                fixture,
                concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/protocols/http/common/tls/lab.crt"
                ),
                concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/protocols/http/common/tls/lab.key"
                ),
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut line = String::new();
        tokio::time::timeout(
            Duration::from_secs(5),
            BufReader::new(server.stdout.take().unwrap()).read_line(&mut line),
        )
        .await
        .unwrap()
        .unwrap();
        let port: u16 = line.trim().parse().unwrap();
        let good = form(format!("https://127.0.0.1:{port}/"));
        assert_eq!(
            execute(&transport().unwrap(), &good.validate().unwrap(), &good)
                .await
                .body,
            "tls-ok"
        );
        let bad = form(format!("https://unmatched.invalid:{port}/"));
        let local = client_builder()
            .unwrap()
            .resolve("unmatched.invalid", ([127, 0, 0, 1], port).into())
            .build()
            .unwrap();
        assert_eq!(
            execute(&local, &bad.validate().unwrap(), &bad)
                .await
                .error
                .unwrap()
                .kind,
            "tls"
        );
        server.kill().await.unwrap();
    }

    #[tokio::test]
    async fn sends_exact_form_and_returns_redirect_without_following() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let target = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut got = Vec::new();
            loop {
                let mut chunk = [0; 4096];
                let size = stream.read(&mut chunk).await.unwrap();
                assert!(size > 0);
                got.extend_from_slice(&chunk[..size]);
                if got.ends_with(b"hello=world") {
                    break;
                }
            }
            let got = String::from_utf8(got).unwrap();
            assert!(got.starts_with("POST /hello?q=exact HTTP/1.1\r\n"));
            assert!(got.to_ascii_lowercase().contains("x-tag: test"));
            stream.write_all(b"HTTP/1.1 302 Found\r\nLocation: /again\r\nContent-Length: 2\r\nSet-Cookie: secret\r\n\r\nOK").await.unwrap();
            assert!(
                tokio::time::timeout(Duration::from_millis(100), listener.accept())
                    .await
                    .is_err()
            );
        });
        let mut input = form(format!("http://{addr}/hello?q=exact"));
        input.method = "POST".into();
        input.body = "hello=world".into();
        input.headers.push(Header {
            name: "X-Tag".into(),
            value: "test".into(),
        });
        let response = execute(&transport().unwrap(), &input.validate().unwrap(), &input).await;
        assert_eq!(response.status_code, Some(302));
        assert_eq!(response.body, "OK");
        assert_eq!(
            response
                .headers
                .iter()
                .find(|h| h.name == "set-cookie")
                .unwrap()
                .value,
            "[已隐去]"
        );
        target.await.unwrap();
    }

    #[tokio::test]
    async fn captures_binary_http_error_with_bound_and_reports_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let target = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                request.push(stream.read_u8().await.unwrap());
            }
            stream
                .write_all(b"HTTP/1.1 500 Error\r\nContent-Length: 100000\r\n\r\n")
                .await
                .unwrap();
            let _ = stream.write_all(&vec![0xff; 100000]).await;
            drop(stream);
            let (_slow, _) = listener.accept().await.unwrap();
            tokio::time::sleep(Duration::from_millis(250)).await;
        });
        let client = transport().unwrap();
        let mut input = form(format!("http://{addr}"));
        let detail = execute(&client, &input.validate().unwrap(), &input).await;
        assert_eq!(detail.status_code, Some(500));
        assert_eq!(detail.body_encoding, "hex");
        assert_eq!(detail.body.len(), MAX_PREVIEW);
        assert!(detail.body_truncated);
        input.timeout_ms = 50;
        let slow = execute(&client, &input.validate().unwrap(), &input).await;
        assert_eq!(slow.error.unwrap().kind, "timeout");
        target.await.unwrap();
    }

    #[test]
    fn published_send_schema_matches_the_handler() {
        let schema = MODULE.config_schema().unwrap();
        let input = json!({"method":"GET","base_url":"http://localhost","relative_url":"/ok","body":"","headers":[],"count":1,"interval_ms":0,"timeout_ms":2000});
        let required = schema["required"].as_array().unwrap();
        assert_eq!(required.len(), input.as_object().unwrap().len());
        for field in required {
            let key = field.as_str().unwrap();
            assert!(input.get(key).is_some() && schema["properties"].get(key).is_some());
            let mut invalid = input.clone();
            invalid.as_object_mut().unwrap().remove(key);
            assert!(from_role_input(invalid).is_err());
        }
        assert!(from_role_input(input).is_ok());
        assert!(schema["properties"].get("url").is_none());
    }

    #[test]
    fn role_request_keeps_the_explicit_origin_and_raw_path_query() {
        let request = serde_json::json!({
            "method":"GET",
            "base_url":"https://[::1]:8443",
            "relative_url":"/demo%2Fpath?x=a%20b&x=c",
            "headers":[],
            "body":"",
            "timeout_ms":1000,
            "count":1,
            "interval_ms":0
        });
        let form = from_role_input(request.clone()).unwrap();
        assert_eq!(form.url, "https://[::1]:8443/demo%2Fpath?x=a%20b&x=c");
        for relative in [
            "//other.test/path",
            "http://other.test/",
            "/\\other.test/",
            "/x#fragment",
        ] {
            let mut rejected = request.clone();
            rejected["relative_url"] = relative.into();
            assert!(from_role_input(rejected).is_err(), "{relative}");
        }
        let mut rejected = request;
        rejected["base_url"] = "https://localhost/prefix".into();
        assert!(from_role_input(rejected).is_err());
    }
}
