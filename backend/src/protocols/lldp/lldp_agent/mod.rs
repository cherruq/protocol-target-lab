pub mod config;
pub mod link;
pub mod runtime;
pub mod verification;

use crate::{
    api::ApiError,
    framework::registry::{Entry, Kind, Manifest, ProtocolRoleModule},
    manager::Shared,
    model::ProtocolConfig,
    shared::managed::{self, ManagedConfig, StartPlan},
    storage::Settings,
};
use anyhow::Context;
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use std::{sync::LazyLock, time::Duration};

static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::parse(include_str!(
        "../../../../../protocols/lldp/lldp_agent/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/lldp/lldp_agent/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "lldp_agent",
        protocol: "lldp",
        role: Kind::Peer,
        name: "LLDP Agent",
    },
    page: "lldp_agent",
    service: Some(|| {
        crate::model::Instance::new("lldp-demo".into(), config::LldpConfig::default())
    }),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke,
    describe,
};

impl ManagedConfig for config::LldpConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;

    fn validate(&self) -> anyhow::Result<()> {
        config::LldpConfig::validate(self)
    }

    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::LldpConfig::patch(self, value)
    }

    fn connection(&self) -> Value {
        connection_basic(self, None)
    }

    fn connection_with_context(
        &self,
        settings: &Settings,
        _deployment: &str,
        _instance: &str,
    ) -> anyhow::Result<Value> {
        Ok(connection_basic(
            self,
            Some(settings.image_for(MODULE.entry.role_id)),
        ))
    }

    fn verification(&self) -> Value {
        verification_spec()
    }

    fn matches_resource(&self, value: &Value) -> bool {
        link::container_matches(value, self)
    }

    fn service_args(&self, image: String, args: &mut Vec<String>) -> anyhow::Result<()> {
        runtime::service_args(self, image, args)
    }

    fn probe<'a>(
        &'a self,
        _deployment: &'a str,
        _instance: &'a str,
        _source_id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async { anyhow::bail!("LLDP readiness requires manager settings") })
    }

    fn probe_with_settings<'a>(
        &'a self,
        settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
        source_id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::probe(
            self, settings, deployment, instance, source_id,
        ))
    }

    fn check_candidate<'a>(
        &'a self,
        _own: Option<&'a Self>,
        _own_id: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async { anyhow::bail!("LLDP preflight requires manager settings") })
    }

    fn preflight_start<'a>(
        &'a self,
        settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
        own: Option<&'a Self>,
        own_id: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::preflight(
            self, settings, deployment, instance, own, own_id,
        ))
    }

    fn prepare_start<'a>(
        &'a self,
        settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
        _previous: Option<&'a Self>,
    ) -> BoxFuture<'a, anyhow::Result<StartPlan>> {
        Box::pin(runtime::prepare_start(self, settings, deployment, instance))
    }

    fn on_start_failure<'a>(
        &'a self,
        settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::on_start_failure(settings, deployment, instance))
    }

    fn cleanup_after_stop<'a>(
        &'a self,
        settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::cleanup_after_stop(settings, deployment, instance))
    }

    fn reconcile_running<'a>(
        &'a self,
        settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
        source_id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::reconcile_running(
            self, settings, deployment, instance, source_id,
        ))
    }
}

fn details(
    _: &crate::manager::Manager,
    data: &crate::manager::Data,
    image_error: Option<&str>,
) -> Value {
    let mut d = managed::details(data, MODULE.entry, image_error);
    d["supported_transports"] = json!(["ETHERNET"]);
    d["supported_features"] = json!([
        "upstream lldpd 1.0.23 IEEE 802.1AB LLDP",
        "isolated owned-data-l2 dual-bridge with group_fwd_mask=0x4000",
        "configurable System Name, System Description, Port Description, TX Interval, TX Hold, and receive-only mode",
        "live lldpcli chassis/neighbor discovery and passive AF_PACKET 0x88CC counters",
        "private management TCP 18090 read-only observer"
    ]);
    d
}

pub(crate) fn describe(
    manager: Shared,
    entry: crate::protocols::Entry,
) -> BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(async move {
        let mut result = managed::describe(
            manager.clone(),
            entry,
            json!({
                "system_name": "plab-lldp-agent",
                "tx_interval": 5,
                "tx_hold": 4,
                "receive_only": false
            }),
            json!({"method": "ALL", "path": config::PATH}),
        )
        .await?;
        result["requests"]["runtime"] = json!({"operation": "runtime", "input": null});
        if let Some(instance_id) = result["workspace"]["id"].as_str().map(str::to_owned) {
            result["connection"] = match tokio::time::timeout(
                Duration::from_secs(5),
                lldp_connection_for_instance(&manager, &instance_id),
            )
            .await
            {
                Ok(Ok(value)) => value,
                Ok(Err(error)) => json!({"available": false, "reason": error.1}),
                Err(_) => {
                    json!({"available": false, "reason": "当前接入信息读取超时；静态说明仍可用。"})
                }
            };
        }
        Ok(result)
    })
}

pub fn verification_spec() -> Value {
    json!({
        "cases": config::CASES,
        "paths": [config::PATH],
        "path_label": "LLDP 验证套件"
    })
}

fn connection_basic(config: &config::LldpConfig, image: Option<&str>) -> Value {
    json!({
        "transport": "ETHERNET",
        "ethertype": "0x88cc",
        "multicast_mac": "01:80:c2:00:00:0e",
        "link_mode": "owned-data-l2",
        "agent_mac": config.agent_mac,
        "test_peer_mac": config.test_peer_mac,
        "system_name": config.system_name,
        "expected_ttl": config.expected_ttl(),
        "receive_only": config.receive_only,
        "observer_port": config::OBSERVER_PORT,
        "access": {"available": false, "reason": "workspace is not running"},
        "tool_commands": [],
        "image": image,
        "commands": [
            "plabctl describe lldp_agent",
            "printf '%s\\n' '{\"operation\":\"runtime\",\"input\":null}' | plabctl invoke lldp_agent --input -",
            "printf '%s\\n' '{\"operation\":\"verification.start\",\"input\":{\"method\":\"ALL\",\"path\":\"lldp\"}}' | plabctl invoke lldp_agent --input -"
        ],
        "notes": [
            "Runs upstream lldpd 1.0.23 bound exclusively to the isolated owned-data-l2 data bridge",
            "Host data bridge sets group_fwd_mask=0x4000 so 01:80:c2:00:00:0e Nearest Bridge frames forward between attached containers",
            "Private read-only observer listens on management IPv4 TCP 18090 only (never published to host ports)",
            "External LLDP tools may join the data network; stopping retains the data network if external containers remain attached"
        ]
    })
}

async fn lldp_connection_for_instance(
    manager: &Shared,
    instance_id: &str,
) -> Result<Value, ApiError> {
    let (deployment, config, source) = {
        let data = manager.data.lock().await;
        let instance = data
            .doc
            .instances
            .iter()
            .find(|i| i.id == instance_id)
            .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "instance not found".into()))?;
        let config = match instance.target_config() {
            ProtocolConfig::Lldp(c) => c.clone(),
            _ => {
                return Err(ApiError(
                    StatusCode::NOT_FOUND,
                    "connection info not implemented for this role".into(),
                ));
            }
        };
        let source = if instance.status == "running" {
            instance.container_id.clone()
        } else {
            None
        };
        (data.doc.deployment_id.clone(), config, source)
    };
    let image = manager.settings.image_for(MODULE.entry.role_id);
    let mut base = connection_basic(&config, Some(image));
    let access = link::connection_access(
        &manager.settings,
        &deployment,
        instance_id,
        source.as_deref(),
        &config,
    )
    .await;
    let mut tools = vec![];
    if access["available"] == true
        && let Some(data_net_id) = access["data_network"]["id"].as_str()
    {
        tools.push(json!({
            "label": "外部 LLDP 工具接入隔离数据网桥（替换镜像与命令）",
            "argv": [
                "docker",
                "run",
                "--rm",
                "--pull",
                "never",
                "--network",
                data_net_id,
                "--cap-drop",
                "ALL",
                "--cap-add",
                "NET_RAW",
                "<tool-image>",
                "<tool-command>"
            ]
        }));
    }
    base["access"] = access;
    base["tool_commands"] = json!(tools);
    Ok(base)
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
                json!({"available": false, "reason": "workspace is not running"}),
            ));
        }
        let config = match instance.applied_config.as_ref() {
            Some(ProtocolConfig::Lldp(config)) => config.clone(),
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
            json!({"available": false, "reason": "workspace is not running"}),
        ));
    };
    let started = tokio::time::Instant::now();
    let observation =
        link::snapshot(&manager.settings, &deployment, &id, &container_id, &config).await;
    Ok(Json(match observation {
        Ok(runtime) => json!({
            "available": true,
            "source_container_id": container_id,
            "runtime": runtime,
            "sample_age_ms": started.elapsed().as_millis() as u64
        }),
        Err(error) => json!({
            "available": false,
            "source_container_id": container_id,
            "reason": format!("{error:#}")
        }),
    }))
}

async fn find_instance_id(manager: &Shared, role_id: &str) -> Result<String, ApiError> {
    manager
        .data
        .lock()
        .await
        .doc
        .instances
        .iter()
        .find(|i| i.role_id == role_id)
        .map(|i| i.id.clone())
        .context("role workspace unavailable")
        .map_err(|_| ApiError(StatusCode::NOT_FOUND, "role workspace unavailable".into()))
}

pub(crate) fn invoke(
    manager: Shared,
    entry: crate::protocols::Entry,
    operation: String,
    input: Value,
) -> BoxFuture<'static, Value> {
    if operation == "runtime" && input.is_null() {
        return Box::pin(async move {
            let id = match find_instance_id(&manager, entry.role_id).await {
                Ok(id) => id,
                Err(e) => return json!({"kind": "rejected", "data": {"message": e.1}}),
            };
            match runtime_info(State(manager), Path(id)).await {
                Ok(Json(data)) => json!({"kind": "result", "data": data}),
                Err(e) => json!({"kind": "rejected", "data": {"message": e.1}}),
            }
        });
    }
    if operation == "connection" && input.is_null() {
        return Box::pin(async move {
            let id = match find_instance_id(&manager, entry.role_id).await {
                Ok(id) => id,
                Err(e) => return json!({"kind": "rejected", "data": {"message": e.1}}),
            };
            match lldp_connection_for_instance(&manager, &id).await {
                Ok(data) => json!({"kind": "result", "data": data}),
                Err(e) => json!({"kind": "rejected", "data": {"message": e.1}}),
            }
        });
    }
    managed::invoke_managed_role(manager, entry, operation, input)
}
