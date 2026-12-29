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
        "../../../../../protocols/dhcp/dhcp_server/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/dhcp/dhcp_server/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "dhcp_server",
        protocol: "dhcp",
        role: Kind::Service,
        name: "DHCP Server",
    },
    page: "dhcp_server",
    service: Some(|| {
        crate::model::Instance::new("dhcp-demo".into(), config::DhcpConfig::default())
    }),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke,
    describe,
};

impl ManagedConfig for config::DhcpConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;

    fn validate(&self) -> anyhow::Result<()> {
        config::DhcpConfig::validate(self)
    }

    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::DhcpConfig::patch(self, value)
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
        Box::pin(async { anyhow::bail!("DHCP readiness requires manager settings") })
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
        Box::pin(async { anyhow::bail!("DHCP preflight requires manager settings") })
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
    d["supported_transports"] = json!(["UDP"]);
    d["supported_features"] = json!([
        "upstream dnsmasq 2.90 RFC 2131 / RFC 2132 DHCPv4 (port=0, DNS disabled)",
        "isolated owned-data-l2 dual-bridge network with static server_ip (never touches host LAN)",
        "configurable subnet_cidr, server_ip, pool_start/pool_end, lease_seconds, Option 3/6/15, and authoritative mode",
        "live dnsmasq.leases table and passive AF_PACKET UDP 67/68 message counters",
        "private management TCP 18091 read-only observer"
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
                "subnet_cidr": "10.240.67.0/24",
                "server_ip": "10.240.67.2",
                "pool_start": "10.240.67.50",
                "pool_end": "10.240.67.150",
                "lease_seconds": 300,
                "authoritative": true
            }),
            json!({"method": "ALL", "path": config::PATH}),
        )
        .await?;
        result["requests"]["runtime"] = json!({"operation": "runtime", "input": null});
        if let Some(instance_id) = result["workspace"]["id"].as_str().map(str::to_owned) {
            result["connection"] = match tokio::time::timeout(
                Duration::from_secs(5),
                dhcp_connection_for_instance(&manager, &instance_id),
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
        "path_label": "DHCPv4 验证套件"
    })
}

fn connection_basic(config: &config::DhcpConfig, image: Option<&str>) -> Value {
    let gateway_ip = config.gateway_ip().unwrap_or_default();
    let subnet_mask = config.subnet_mask().unwrap_or_default();
    json!({
        "transport": "UDP",
        "server_port": 67,
        "client_port": 68,
        "link_mode": "owned-data-l2",
        "subnet_cidr": config.subnet_cidr,
        "subnet_mask": subnet_mask,
        "gateway_ip": gateway_ip,
        "server_ip": config.server_ip,
        "pool_start": config.pool_start,
        "pool_end": config.pool_end,
        "lease_seconds": config.lease_seconds,
        "router_ip": config.router_ip,
        "dns_server_ip": config.dns_server_ip,
        "domain_name": config.domain_name,
        "authoritative": config.authoritative,
        "test_peer_mac": config.test_peer_mac,
        "observer_port": config::OBSERVER_PORT,
        "access": {"available": false, "reason": "workspace is not running"},
        "tool_commands": [],
        "image": image,
        "commands": [
            "plabctl describe dhcp_server",
            "printf '%s\\n' '{\"operation\":\"runtime\",\"input\":null}' | plabctl invoke dhcp_server --input -",
            "printf '%s\\n' '{\"operation\":\"verification.start\",\"input\":{\"method\":\"ALL\",\"path\":\"dhcp\"}}' | plabctl invoke dhcp_server --input -"
        ],
        "notes": [
            "Runs upstream dnsmasq 2.90 with port=0 (pure DHCPv4, DNS disabled) bound exclusively to the isolated data bridge",
            "Data bridge uses the configured RFC 1918 subnet_cidr with first host reserved as gateway and server fixed at server_ip",
            "Private read-only observer listens on management IPv4 TCP 18091 only (never published to host ports)",
            "External DHCP clients/fuzzers may join the data network; stopping retains the data network if external containers remain attached"
        ]
    })
}

async fn dhcp_connection_for_instance(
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
            ProtocolConfig::Dhcp(c) => c.clone(),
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
            "label": "外部 DHCP 工具接入隔离数据网桥（替换镜像与命令）",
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
            Some(ProtocolConfig::Dhcp(config)) => config.clone(),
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
            match dhcp_connection_for_instance(&manager, &id).await {
                Ok(data) => json!({"kind": "result", "data": data}),
                Err(e) => json!({"kind": "rejected", "data": {"message": e.1}}),
            }
        });
    }
    managed::invoke_managed_role(manager, entry, operation, input)
}
