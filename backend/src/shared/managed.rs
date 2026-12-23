use crate::{
    api::ApiError,
    manager::{Data, Shared},
};
use anyhow::Result;
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use futures_util::future::BoxFuture;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct StartPlan {
    pub network: String,
    pub extra_docker_args: Vec<String>,
    pub extra_worker_args: Vec<String>,
}

impl Default for StartPlan {
    fn default() -> Self {
        Self {
            network: "host".into(),
            extra_docker_args: vec![],
            extra_worker_args: vec![],
        }
    }
}

pub trait ManagedConfig: Sized + Clone + Serialize + DeserializeOwned {
    const ROLE_ID: &'static str;
    fn validate(&self) -> Result<()>;
    fn patch(&self, value: Value) -> Result<Self>;
    fn connection(&self) -> Value;
    fn connection_with_context(
        &self,
        _settings: &crate::storage::Settings,
        _deployment: &str,
        _instance: &str,
    ) -> Result<Value> {
        Ok(self.connection())
    }
    fn verification(&self) -> Value;
    fn matches_resource(&self, value: &Value) -> bool;
    fn service_args(&self, image: String, args: &mut Vec<String>) -> Result<()>;
    fn probe<'a>(
        &'a self,
        deployment: &'a str,
        instance: &'a str,
        source_id: &'a str,
    ) -> BoxFuture<'a, Result<()>>;
    fn probe_with_settings<'a>(
        &'a self,
        _settings: &'a crate::storage::Settings,
        deployment: &'a str,
        instance: &'a str,
        source_id: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        self.probe(deployment, instance, source_id)
    }
    fn check_candidate<'a>(
        &'a self,
        own: Option<&'a Self>,
        own_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<()>>;
    fn preflight_start<'a>(
        &'a self,
        _settings: &'a crate::storage::Settings,
        _deployment: &'a str,
        _instance: &'a str,
        own: Option<&'a Self>,
        own_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<()>> {
        self.check_candidate(own, own_id)
    }
    fn prepare_start<'a>(
        &'a self,
        _settings: &'a crate::storage::Settings,
        _deployment: &'a str,
        _instance: &'a str,
        _previous: Option<&'a Self>,
    ) -> BoxFuture<'a, Result<StartPlan>> {
        Box::pin(async { Ok(StartPlan::default()) })
    }
    fn after_start_ready<'a>(
        &'a self,
        _settings: &'a crate::storage::Settings,
        _deployment: &'a str,
        _instance: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn on_start_failure<'a>(
        &'a self,
        _settings: &'a crate::storage::Settings,
        _deployment: &'a str,
        _instance: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn cleanup_after_stop<'a>(
        &'a self,
        _settings: &'a crate::storage::Settings,
        _deployment: &'a str,
        _instance: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn reconcile_running<'a>(
        &'a self,
        _settings: &'a crate::storage::Settings,
        _deployment: &'a str,
        _instance: &'a str,
        _source_id: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

pub trait ManagedVerification: Sized {
    type Config: ManagedConfig;
    const LIMITS: (u64, u64);
    const STDERR_LIMIT: usize = 8192;
    const STRICT_STDERR: bool = false;
    const CLEANUP_TIMEOUT_SECS: u64 = 20;

    fn validate(config: &Self::Config, request: &Value) -> Result<()>;
    fn preflight<'a>(
        config: &'a Self::Config,
        request: &'a Value,
        metadata: &'a Value,
        resource: &'a Value,
        image: &'a str,
        deployment: &'a str,
    ) -> BoxFuture<'a, Result<()>>;
    #[allow(clippy::too_many_arguments)]
    fn preflight_with_settings<'a>(
        config: &'a Self::Config,
        _settings: &'a crate::storage::Settings,
        request: &'a Value,
        metadata: &'a Value,
        resource: &'a Value,
        image: &'a str,
        deployment: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Self::preflight(config, request, metadata, resource, image, deployment)
    }
    fn prepare<'a>(
        config: &'a Self::Config,
        run: &'a crate::testing::TestRun,
        deployment: &'a str,
        image: &'a str,
        args: &'a mut Vec<String>,
    ) -> BoxFuture<'a, Result<Self>>;
    fn prepare_with_settings<'a>(
        config: &'a Self::Config,
        _settings: &'a crate::storage::Settings,
        run: &'a crate::testing::TestRun,
        deployment: &'a str,
        image: &'a str,
        args: &'a mut Vec<String>,
    ) -> BoxFuture<'a, Result<Self>> {
        Self::prepare(config, run, deployment, image, args)
    }
    fn parse_progress_line(
        &self,
        _config: &Self::Config,
        _run: &crate::testing::TestRun,
        _line: &[u8],
        _previous: Option<&Value>,
    ) -> Result<Option<Value>> {
        Ok(None)
    }
    fn confirm<'a>(
        self,
        config: &'a Self::Config,
        run: &'a crate::testing::TestRun,
        deployment: &'a str,
        target: &'a [Value],
        report: &'a mut Value,
    ) -> BoxFuture<'a, ()>;
    fn confirm_with_settings<'a>(
        self,
        config: &'a Self::Config,
        _settings: &'a crate::storage::Settings,
        run: &'a crate::testing::TestRun,
        deployment: &'a str,
        target: &'a [Value],
        report: &'a mut Value,
    ) -> BoxFuture<'a, ()> {
        self.confirm(config, run, deployment, target, report)
    }
}

pub fn details(data: &Data, entry: crate::protocols::Entry, image_error: Option<&str>) -> Value {
    let workspace = data
        .doc
        .instances
        .iter()
        .find(|instance| instance.role_id == entry.role_id);
    let status = if data.config_error.is_some() {
        "unavailable"
    } else if data.docker_error.is_some() {
        "environment-unavailable"
    } else {
        match workspace.map(|instance| instance.status.as_str()) {
            Some("stopped") if image_error.is_some() => "environment-unavailable",
            Some(status) => status,
            None => "unavailable",
        }
    };
    let error = data
        .config_error
        .as_deref()
        .or(data.docker_error.as_deref())
        .or(image_error)
        .or_else(|| {
            workspace.and_then(|instance| {
                instance
                    .runtime_error
                    .as_deref()
                    .or(instance.error.as_deref())
            })
        });

    json!({"workspace":workspace.map(|i|i.view()),"available":data.config_error.is_none(),"status":status,"error":error})
}

pub fn logs(
    manager: Shared,
    entry: crate::protocols::Entry,
) -> BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(async move {
        let id = {
            let data = manager.data.lock().await;
            data.doc
                .instances
                .iter()
                .find(|instance| instance.role_id == entry.role_id)
                .map(|instance| instance.id.clone())
                .ok_or_else(|| {
                    ApiError(StatusCode::NOT_FOUND, "role workspace unavailable".into())
                })?
        };
        Ok(json!({"lines":manager.logs(&id).await?,"source":"docker"}))
    })
}

pub(crate) fn invoke_managed_role(
    manager: Shared,
    entry: crate::protocols::Entry,
    operation: String,
    input: Value,
) -> BoxFuture<'static, Value> {
    Box::pin(async move {
        match managed_role_call(manager, entry, &operation, input).await {
            Ok(reply) => reply,
            Err(error) => json!({"kind":"rejected","data":{"message":error.1}}),
        }
    })
}

pub async fn managed_role_call(
    manager: Shared,
    entry: crate::protocols::Entry,
    operation: &str,
    input: Value,
) -> Result<Value, ApiError> {
    if operation == "status" && input.is_null() {
        let image_errors = manager.cached_image_errors().await;
        let data = manager.data.lock().await;
        let mut status = details(
            &data,
            entry,
            image_errors.get(entry.role_id).map(String::as_str),
        );
        status["role_id"] = json!(entry.role_id);
        return Ok(json!({"kind":"result","data":status}));
    }
    let id = {
        let data = manager.data.lock().await;
        data.doc
            .instances
            .iter()
            .find(|instance| instance.role_id == entry.role_id)
            .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "role workspace unavailable".into()))?
            .id
            .clone()
    };
    let result = match operation {
        "configure" if input.is_object() => manager.patch_config(&id, input).await?,
        "start" | "stop" | "restart" if input.is_null() => {
            manager.begin(&id, operation).await?;
            return Ok(json!({"kind":"accepted","data":{"task_type":"lifecycle"}}));
        }
        "connection" if input.is_null() => connection_info(State(manager), Path(id)).await?.0,
        "logs" if input.is_null() => {
            json!({"lines":manager.logs(&id).await?,"source":"docker"})
        }
        "verification.status" if input.is_null() => tests(State(manager), Path(id)).await?.0,
        "verification.start" if input.is_object() => {
            crate::testing::begin(&manager, &id, input).await?;
            return Ok(json!({"kind":"accepted","data":{"task_type":"verification"}}));
        }
        _ => {
            return Err(ApiError(
                StatusCode::UNPROCESSABLE_ENTITY,
                "unsupported operation or invalid input".into(),
            ));
        }
    };
    Ok(json!({"kind":"result","data":result}))
}

pub async fn describe(
    manager: Shared,
    entry: crate::protocols::Entry,
    patch: Value,
    verify: Value,
) -> Result<Value, ApiError> {
    let id = entry.role_id;
    let (workspace, configuration_error) = {
        let data = manager.data.lock().await;
        if data.config_error.is_some() {
            (None, data.config_error.clone())
        } else {
            (
                data.doc
                    .instances
                    .iter()
                    .find(|instance| instance.role_id == entry.role_id)
                    .map(|instance| instance.view()),
                None,
            )
        }
    };
    let mut connection = json!({"available":false,"reason":"工作台尚未初始化或配置不可用。"});
    let mut verification = connection.clone();
    if let Some(instance) = &workspace
        && let Some(instance_id) = instance["id"].as_str()
    {
        connection = match tokio::time::timeout(
            Duration::from_secs(5),
            connection_info(State(manager.clone()), Path(instance_id.into())),
        )
        .await
        {
            Ok(Ok(Json(value))) => value,
            Ok(Err(error)) => json!({"available":false,"reason":error.1}),
            Err(_) => {
                json!({"available":false,"reason":"当前接入信息读取超时；静态说明仍可用。"})
            }
        };
        verification = tests(State(manager.clone()), Path(instance_id.into()))
            .await?
            .0;
    }
    let requests = json!({
           "status":{"operation":"status","input":null},

    "configure":{"operation":"configure","input":patch},
           "start":{"operation":"start","input":null},
           "stop":{"operation":"stop","input":null},
           "restart":{"operation":"restart","input":null},
           "connection":{"operation":"connection","input":null},

    "verification_start":{"operation":"verification.start","input":verify},
           "verification_status":{"operation":"verification.status","input":null},
           "logs":{"operation":"logs","input":null}
       });
    Ok(json!({
        "schema_version":1,
        "manager_version":env!("CARGO_PKG_VERSION"),
        "role_id":id,
        "protocol":entry.protocol,
        "role":entry.role,
        "name":entry.name,
        "language":"zh-CN",
        "sections":crate::descriptions::sections(entry.role_id),
        "configuration":{

            "saved":workspace.as_ref().map(|value| &value["config"]),
            "applied":workspace.as_ref().map(|value| &value["applied_config"]),
            "error":configuration_error
        },
        "connection":connection,
        "verification":verification,
        "workspace":workspace,
        "commands":{
            "describe":["plabctl","describe",id],
            "invoke":["plabctl","invoke",id,"--input","request.json"]
        },
        "requests":requests,
        "notes":[
            "说明、schema、接入和验证信息均由同一管理服务提供。",
            "保存配置与当前生效配置分别列出；读取此命令不会保存、启停或执行客户端测试。",
            "静态说明列出支持范围和各分支，实际可用测试以verification.cases/paths及当前生效配置为准。"
        ]
    }))
}

async fn tests(
    State(manager): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let data = manager.data.lock().await;
    let instance = data
        .doc
        .instances
        .iter()
        .find(|instance| instance.id == id)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "instance not found".into()))?;
    let config = instance.target_config();

    let mut result = config.verification();
    result["current"] = json!(data.tests.get(&id));
    result["session_id"] = json!(manager.session_id);
    let labels = crate::descriptions::case_labels(config.role_id());
    if let Some(labels) = labels.as_object()
        && !labels.is_empty()
    {
        result["case_labels"] = Value::Object(labels.clone());
    }
    Ok(Json(result))
}

async fn connection_info(
    State(manager): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let data = manager.data.lock().await;
    let instance = data
        .doc
        .instances
        .iter()
        .find(|i| i.id == id)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "instance not found".into()))?;
    Ok(Json(instance.target_config().connection_with_context(
        &manager.settings,
        &data.doc.deployment_id,
        &instance.id,
    )?))
}
