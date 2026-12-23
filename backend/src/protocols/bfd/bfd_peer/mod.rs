pub mod runtime;
pub mod verification;
use crate::framework::registry::Manifest;
use crate::framework::registry::{Entry, Kind, ProtocolRoleModule};
use crate::{api::ApiError, manager::Shared};
use serde_json::{Value, json};
use std::sync::LazyLock;

static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::parse(include_str!(
        "../../../../../protocols/bfd/bfd_peer/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/bfd/bfd_peer/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "bfd_peer",
        protocol: "bfd",
        role: Kind::Peer,
        name: "BFD Peer",
    },
    page: "bfd_peer",
    service: Some(|| crate::model::Instance::new("bfd-demo".into(), config::BfdConfig::default())),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(schema),
    invoke,
    describe,
};
pub mod config;
use crate::shared::managed::{self, ManagedConfig};
impl ManagedConfig for config::BfdConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;
    fn validate(&self) -> anyhow::Result<()> {
        config::BfdConfig::validate(self)
    }
    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::BfdConfig::patch(self, value)
    }
    fn connection(&self) -> Value {
        connection(self)
    }
    fn verification(&self) -> Value {
        verification(self)
    }
    fn matches_resource(&self, value: &Value) -> bool {
        config::container_matches(value)
    }
    fn service_args(&self, image: String, args: &mut Vec<String>) -> anyhow::Result<()> {
        runtime::service_args(self, image, args)
    }
    fn probe<'a>(
        &'a self,
        deployment: &'a str,
        instance: &'a str,
        source_id: &'a str,
    ) -> futures_util::future::BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::probe(self, deployment, instance, source_id))
    }
    fn check_candidate<'a>(
        &'a self,
        own: Option<&'a Self>,
        own_id: Option<&'a str>,
    ) -> futures_util::future::BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(config::preflight(self, own, own_id))
    }
}
fn details(
    _: &crate::manager::Manager,
    data: &crate::manager::Data,
    image_error: Option<&str>,
) -> Value {
    let mut d = managed::details(data, MODULE.entry, image_error);
    d["implementation"] = json!("IPv4 single-hop active BFD Control");
    d["supported_transports"] = json!(["UDP"]);
    d["supported_features"] = json!([
        "single-hop TTL255/interface validation",
        "Down/Init/Up",
        "Poll/Final",
        "normal/poll/quiet/wrong-your/ttl254/short target modes"
    ]);
    d
}
use crate::model::ProtocolConfig;
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use config::schema;
pub(crate) fn describe(
    manager: Shared,
    entry: crate::protocols::Entry,
) -> futures_util::future::BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(async move {
        let mut result = managed::describe(
            manager,
            entry,
            json!({"detect_mult":3}),
            json!({"method":"ALL","path":config::PATH}),
        )
        .await?;
        result["requests"]["runtime"] = json!({"operation":"runtime","input":null});
        Ok(result)
    })
}
pub fn verification(config: &config::BfdConfig) -> Value {
    json!({"cases":config.cases(),"paths":[config::PATH],"target_scenario":config.scenario.mode(),"path_label":"会话"})
}
pub fn connection(config: &config::BfdConfig) -> Value {
    json!({
        "base_url":format!("bfd://{}:{}",config.bind_ip,config::PORT),
        "host":config.bind_ip,
        "port":config::PORT,
        "peer_ip":config.peer_ip,
        "target_interface":config.interface,
        "source_port":config.source_port,
        "scenario":config.scenario,
        "commands":["plabctl invoke bfd_peer --input request.json"],
        "client_execution":{
            "receiver_ip":config.peer_ip,
            "receiver_port":config::PORT,
            "interface":"Use the actual counterpart interface; target_interface is not the remote client interface",
            "observer":"Private target loopback18084. External complete verification requires an explicit task-owned read-only tunnel and validated boot/runtime identities; no application auto-SSH"
        },
        "notes":[
            "Process running readiness and actual BFD peer Up are separate states",
            "ALL verifies the currently applied target scenario twice; six-mode coverage requires six explicit configurations",
            "Built-in tests require peer_ip to belong to the manager host and an idle peer; existing BFD peers are not evicted",
            "IPv4 single-hop Control with actual incoming TTL255/interface checks; no Echo, authentication, Demand, multihop or routing SLA claim"
        ]
    })
}
async fn runtime_info(
    State(manager): State<Shared>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let (deployment, config, container_id) = {
        let data = manager.data.lock().await;
        let instance = data
            .doc
            .instances
            .iter()
            .find(|instance| instance.id == id)
            .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "instance not found".into()))?;
        if instance.status != "running" {
            return Ok(Json(
                json!({"available":false,"reason":"workspace is not running"}),
            ));
        }
        let config = match instance.applied_config.as_ref() {
            Some(ProtocolConfig::Bfd(config)) => config.clone(),
            _ => {
                return Err(ApiError(
                    StatusCode::NOT_FOUND,
                    "runtime state not implemented for this role".into(),
                ));
            }
        };
        (
            data.doc.deployment_id.clone(),
            config,
            instance.container_id.clone(),
        )
    };
    let Some(container_id) = container_id else {
        return Ok(Json(
            json!({"available":false,"reason":"workspace is not running"}),
        ));
    };
    let started = tokio::time::Instant::now();
    let observation = config::snapshot(&deployment, &id, &container_id, &config).await;
    Ok(Json(match observation {
        Ok(runtime) => json!({
            "available":true,
            "source_container_id":container_id,
            "runtime":runtime,
            "sample_age_ms":started.elapsed().as_millis() as u64
        }),
        Err(error) => json!({
            "available":false,
            "source_container_id":container_id,
            "reason":format!("{error:#}")
        }),
    }))
}

pub(crate) fn invoke(
    manager: Shared,
    entry: crate::protocols::Entry,
    operation: String,
    input: Value,
) -> futures_util::future::BoxFuture<'static, Value> {
    if operation != "runtime" || !input.is_null() {
        return managed::invoke_managed_role(manager, entry, operation, input);
    }
    Box::pin(async move {
        let id = manager
            .data
            .lock()
            .await
            .doc
            .instances
            .iter()
            .find(|i| i.role_id == entry.role_id)
            .map(|i| i.id.clone())
            .unwrap_or_default();
        match runtime_info(State(manager), Path(id)).await {
            Ok(Json(data)) => json!({"kind":"result","data":data}),
            Err(e) => json!({"kind":"rejected","data":{"message":e.1}}),
        }
    })
}
