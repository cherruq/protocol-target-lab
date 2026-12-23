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
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use std::sync::LazyLock;

static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::parse(include_str!(
        "../../../../../protocols/mpls/mpls_icmp_echo_responder/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/mpls/mpls_icmp_echo_responder/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "mpls_icmp_echo_responder",
        protocol: "mpls",
        role: Kind::Service,
        name: "MPLS ICMP Echo Responder",
    },
    page: "mpls_icmp_echo_responder",
    service: Some(|| {
        crate::model::Instance::new("mpls-demo".into(), config::MplsConfig::default())
    }),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke,
    describe,
};

impl ManagedConfig for config::MplsConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;

    fn validate(&self) -> anyhow::Result<()> {
        config::MplsConfig::validate(self)
    }

    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::MplsConfig::patch(self, value)
    }

    fn connection(&self) -> Value {
        connection_basic(self)
    }

    fn connection_with_context(
        &self,
        settings: &Settings,
        _deployment: &str,
        _instance: &str,
    ) -> anyhow::Result<Value> {
        connection(self, settings)
    }

    fn verification(&self) -> Value {
        verification_spec(self)
    }

    fn matches_resource(&self, value: &Value) -> bool {
        link::container_matches(value, self)
    }

    fn service_args(&self, image: String, args: &mut Vec<String>) -> anyhow::Result<()> {
        runtime::service_args(self, image, args)
    }

    fn probe<'a>(
        &'a self,
        deployment: &'a str,
        instance: &'a str,
        source_id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::probe(self, deployment, instance, source_id))
    }

    fn check_candidate<'a>(
        &'a self,
        _own: Option<&'a Self>,
        _own_id: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async { anyhow::bail!("MPLS preflight requires deployment and instance context") })
    }

    fn preflight_start<'a>(
        &'a self,
        _settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
        own: Option<&'a Self>,
        own_id: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::preflight(self, deployment, instance, own, own_id))
    }

    fn prepare_start<'a>(
        &'a self,
        _settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
        _previous: Option<&'a Self>,
    ) -> BoxFuture<'a, anyhow::Result<StartPlan>> {
        Box::pin(runtime::prepare_start(self, deployment, instance))
    }

    fn after_start_ready<'a>(
        &'a self,
        _settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::after_start_ready(deployment, instance))
    }

    fn on_start_failure<'a>(
        &'a self,
        _settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::on_start_failure(deployment, instance))
    }

    fn cleanup_after_stop<'a>(
        &'a self,
        _settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::cleanup_after_stop(deployment, instance))
    }

    fn reconcile_running<'a>(
        &'a self,
        _settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
        source_id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::reconcile_running(
            self, deployment, instance, source_id,
        ))
    }
}

fn details(
    _: &crate::manager::Manager,
    data: &crate::manager::Data,
    image_error: Option<&str>,
) -> Value {
    let mut d = managed::details(data, MODULE.entry, image_error);
    d["implementation"] =
        json!("Finite single-label MPLS/IPv4 ICMP software target with fourteen output scenarios");
    d["supported_transports"] = json!(["ETHERNET"]);
    d["wire_profiles"] = json!(["mpls-single-label-ipv4-icmp-echo"]);
    d["supported_features"] = json!([
        "single-label 0x8847 request to plain 0x0800 ICMP Echo reply",
        "fourteen finite output scenarios",
        "same-image disposable actual L2 client; short-ethernet 13-byte TX may be environment_limited",
        "private TCP 18089 read-only observer"
    ]);
    d
}

pub(crate) fn describe(
    manager: Shared,
    entry: crate::protocols::Entry,
) -> BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(async move {
        let mut result = managed::describe(
            manager,
            entry,
            json!({"label": 58, "reply_ttl": 64, "scenario": {"mode": "normal"}}),
            json!({"method": "ALL", "path": config::PATH}),
        )
        .await?;
        result["requests"]["runtime"] = json!({"operation": "runtime", "input": null});
        result["requests"]["interfaces"] = json!({"operation": "interfaces", "input": null});
        Ok(result)
    })
}

pub fn verification_spec(config: &config::MplsConfig) -> Value {
    let budget = config.test_budget("ALL").ok();
    json!({
        "cases": config.cases(),
        "paths": [config::PATH],
        "path_label": "单标签 Echo",
        "case_labels": {
            "ECHO": "基础单标签回显（ECHO · 2 轮）",
            "TC_TTL": "TC 与标签 TTL 边界（TC_TTL · 2 轮）",
            "PADDING": "以太网尾部填充分离（PADDING · 2 轮）",
            "INVALID_REQUEST": "非法请求拒绝与静默窗（INVALID_REQUEST · 2 轮）",
            "ALL": "当前生效场景全量验证（ALL · 8 项）",
            "TX_BOUNDARY": "13 字节发送边界验证（TX_BOUNDARY · 6 项，不含实收）"
        },
        "verification_layers": {
            "ALL": "ethernet_receive",
            "TX_BOUNDARY": "tx_boundary"
        },
        "case_requirements": {
            "TX_BOUNDARY": {
                "scenario": "short-ethernet",
                "image_capability": format!("{}=1", config::TX_BOUNDARY_SCHEMA),
                "checks": 6,
                "actual_requests": 18,
                "actual_responses": 0,
                "included_in_all": false,
                "wire_receive_verified": false
            }
        },
        "test_budget": {
            "available": budget.is_some(),
            "budget": budget
        }
    })
}

fn external_peer_template(c: &config::MplsConfig) -> anyhow::Result<Value> {
    if c.link.is_bridge() {
        return Ok(Value::Null);
    }
    let mut argv = vec![
        "docker".into(),
        "run".into(),
        "--rm".into(),
        "--network".into(),
        "host".into(),
        "--user".into(),
        "0:0".into(),
        "--cap-drop".into(),
        "ALL".into(),
        "--cap-add".into(),
        "NET_RAW".into(),
        "--ipc".into(),
        "private".into(),
        "--entrypoint".into(),
        "python3".into(),
        "<exact-source-image-id>".into(),
        "-u".into(),
        "/opt/protocol-target-lab/client.py".into(),
    ];
    argv.extend(config::config_args(c)?);
    argv.extend([
        "--interface".into(),
        "<peer-interface>".into(),
        "--observer-host".into(),
        "127.0.0.1".into(),
        "--observer-port".into(),
        config::OBSERVER_PORT.to_string(),
        "--expected-boot-id".into(),
        "<runtime.boot_id>".into(),
        "--expected-runtime-id".into(),
        "<runtime.runtime_id>".into(),
        "--method".into(),
        "ALL".into(),
        "--path".into(),
        config::PATH.into(),
    ]);
    Ok(json!({
        "argv": argv,
        "observer_forward": [
            "ssh",
            "-N",
            "-L",
            format!("127.0.0.1:{0}:127.0.0.1:{0}", config::OBSERVER_PORT),
            "<target-ssh>"
        ],
        "requires": [
            "Record actual running source Image/boot/runtime identity using plabctl invoke mpls_icmp_echo_responder --input '{\"operation\":\"runtime\",\"input\":null}'; replace every placeholder",
            "Explicitly select the actual different UP Ethernet counterpart matching client_mac on the counterpart host",
            "Establish only the manual read-only observer forward; raw MPLS/IPv4 protocol traffic traverses the chosen Ethernet link",
            "Recheck original source identities afterwards and stop only the task-owned forward"
        ],
        "notes": [
            "Manual command template; Web never executes remote SSH",
            "Builtin client needs a unique different existing counterpart NIC on this host; external counterpart interface is selected explicitly"
        ]
    }))
}

fn connection_basic(c: &config::MplsConfig) -> Value {
    json!({
        "transport": "ETHERNET",
        "role": "mpls-single-label-icmp-echo-target",
        "link_mode": c.link.mode(),
        "link": c.link,
        "source_mac": c.source_mac,
        "source_ip": c.source_ip,
        "client_mac": c.client_mac,
        "client_ip": c.client_ip,
        "label": c.label,
        "reply_ttl": c.reply_ttl,
        "scenario": c.scenario,
        "external_peer": external_peer_template(c).unwrap_or(Value::Null),
        "commands": [
            "plabctl describe mpls_icmp_echo_responder",
            "printf '%s\\n' '{\"operation\":\"runtime\",\"input\":null}' | plabctl invoke mpls_icmp_echo_responder --input -",
            "printf '%s\\n' '{\"operation\":\"verification.start\",\"input\":{\"method\":\"ALL\",\"path\":\"echo\"}}' | plabctl invoke mpls_icmp_echo_responder --input -"
        ],
        "client_execution": {
            "role": "MPLS 0x8847 request sender and plain 0x0800 IPv4 Echo reply receiver",
            "bridge": "Distinct source and disposable peer veths on owned internal L2 bridge; simulated role IPs are not assigned OS addresses",
            "host": "Existing Ethernet NICs remain read-only; exact configured MACs required",
            "observer": format!("Private TCP {} read-only observation (unpublished on bridge or 127.0.0.1 only on host), not an MPLS business port", config::OBSERVER_PORT)
        },
        "notes": [
            "Finite software profile, not a general MPLS router or native label switching",
            "ALL verifies current applied output scenario in 8 checks; no silent switch to normal",
            "Fault verification is distinct from successful normal Echo; TX submitted does not prove remote reception",
            "13-byte short-ethernet output may fail actual kernel TX with EINVAL (22); recorded tx_error/environment_limited is never treated as silence success"
        ]
    })
}

pub fn connection(c: &config::MplsConfig, settings: &Settings) -> anyhow::Result<Value> {
    let mut result = connection_basic(c);
    result["image"] = json!(settings.image_for(MODULE.entry.role_id));
    result["external_peer"] = external_peer_template(c)?;
    Ok(result)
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
            Some(ProtocolConfig::Mpls(config)) => config.clone(),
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
    let observation = link::snapshot(&deployment, &id, &container_id, &config).await;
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
) -> BoxFuture<'static, Value> {
    if operation == "interfaces" && input.is_null() {
        return Box::pin(async move {
            match crate::shared::l2::ethernet_interface_choices().await {
                Ok(choices) => json!({"kind": "result", "data": choices}),
                Err(error) => json!({"kind": "rejected", "data": {
                    "code": "interfaces_unavailable",
                    "message": format!("{error:#}")
                }}),
            }
        });
    }
    if operation == "runtime" && input.is_null() {
        return Box::pin(async move {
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
        });
    }
    managed::invoke_managed_role(manager, entry, operation, input)
}
