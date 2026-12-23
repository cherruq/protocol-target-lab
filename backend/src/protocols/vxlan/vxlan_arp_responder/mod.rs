pub mod config;
pub mod runtime;
pub mod verification;

use crate::{
    api::ApiError,
    framework::registry::{Entry, Kind, Manifest, ProtocolRoleModule},
    manager::Shared,
    model::ProtocolConfig,
    shared::managed::{self, ManagedConfig},
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde_json::{Value, json};
use std::sync::LazyLock;

static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::parse(include_str!(
        "../../../../../protocols/vxlan/vxlan_arp_responder/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/vxlan/vxlan_arp_responder/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "vxlan_arp_responder",
        protocol: "vxlan",
        role: Kind::Service,
        name: "VXLAN ARP Responder",
    },
    page: "vxlan_arp_responder",
    service: Some(|| {
        crate::model::Instance::new("vxlan-demo".into(), config::VxlanConfig::default())
    }),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke,
    describe,
};

impl ManagedConfig for config::VxlanConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;

    fn validate(&self) -> anyhow::Result<()> {
        config::VxlanConfig::validate(self)
    }

    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::VxlanConfig::patch(self, value)
    }

    fn connection(&self) -> Value {
        connection(self)
    }

    fn verification(&self) -> Value {
        verification_spec(self)
    }

    fn matches_resource(&self, value: &Value) -> bool {
        runtime::container_matches(value)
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
        Box::pin(runtime::preflight(self, own, own_id))
    }
}

fn details(
    _: &crate::manager::Manager,
    data: &crate::manager::Data,
    image_error: Option<&str>,
) -> Value {
    let mut d = managed::details(data, MODULE.entry, image_error);
    d["implementation"] = json!("IPv4 unicast VXLAN Ethernet/IPv4 ARP software VTEP");
    d["supported_transports"] = json!(["UDP"]);
    d["supported_features"] = json!([
        "vxlan-ipv4-arp profile",
        "fixed peer_port return path",
        "11 target-side modes",
        "private 127.0.0.1:18085 causal observer"
    ]);
    d
}

pub(crate) fn describe(
    manager: Shared,
    entry: crate::protocols::Entry,
) -> futures_util::future::BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(async move {
        let mut result = managed::describe(
            manager,
            entry,
            json!({"vni": 1001}),
            json!({"method": "ALL", "path": config::PATH}),
        )
        .await?;
        result["requests"]["runtime"] = json!({"operation": "runtime", "input": null});
        Ok(result)
    })
}

pub fn verification_spec(config: &config::VxlanConfig) -> Value {
    json!({
        "cases": config::CASES,
        "paths": [config::PATH],
        "target_scenario": config.scenario.mode(),
        "path_label": "协议路径",
        "case_labels": {
            "ARP": "标准广播与单播 ARP（ARP）",
            "RESERVED_BITS": "忽略 VXLAN 保留位（RESERVED_BITS）",
            "REQUEST_THA": "忽略请求 THA（REQUEST_THA）",
            "INVALID_REQUEST": "非法请求拒绝（INVALID_REQUEST）",
            "ALL": "当前模式全量验证（ALL · 8 项）"
        }
    })
}

pub fn connection(config: &config::VxlanConfig) -> Value {
    json!({
        "base_url": format!("vxlan://{}:{}", config.bind_ip, config.port),
        "host": config.bind_ip,
        "port": config.port,
        "peer_ip": config.peer_ip,
        "peer_port": config.peer_port,
        "source_port": config.source_port,
        "vni": config.vni,
        "inner_ip": config.inner_ip,
        "inner_mac": config.inner_mac,
        "requester_ip": config.requester_ip,
        "requester_mac": config.requester_mac,
        "reply_padding": config.reply_padding,
        "scenario": config.scenario,
        "commands": [
            "plabctl describe vxlan_arp_responder",
            "printf '%s\\n' '{\"operation\":\"runtime\",\"input\":null}' | plabctl invoke vxlan_arp_responder --input -",
            "printf '%s\\n' '{\"operation\":\"verification.start\",\"input\":{\"method\":\"ALL\",\"path\":\"arp\"}}' | plabctl invoke vxlan_arp_responder --input -"
        ],
        "client_execution": {
            "receiver_ip": config.peer_ip,
            "receiver_port": config.peer_port,
            "observer": format!(
                "Private target loopback {}:{}; external full verification requires explicit read-only forwarding and validated source identities",
                config::OBSERVER_HOST,
                config::OBSERVER_PORT
            )
        },
        "notes": [
            "Finite IPv4 VXLAN ARP responder; no general L2 forwarding or IPv4/ICMP service",
            "Response uses fixed peer_port, never the Request source port",
            "ALL verifies the current applied target mode with 8 checks; eleven-mode coverage requires eleven explicit configurations",
            "Built-in client executes on manager host; peer_ip must already be local and peer_port free",
            "Readiness proves local socket and event-loop health, not a connected tunnel"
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
                json!({"available": false, "reason": "workspace is not running"}),
            ));
        }
        let config = match instance.applied_config.as_ref() {
            Some(ProtocolConfig::Vxlan(config)) => config.clone(),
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
    let observation = runtime::snapshot(&deployment, &id, &container_id, &config).await;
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
            Ok(Json(data)) => json!({"kind": "result", "data": data}),
            Err(e) => json!({"kind": "rejected", "data": {"message": e.1}}),
        }
    })
}
