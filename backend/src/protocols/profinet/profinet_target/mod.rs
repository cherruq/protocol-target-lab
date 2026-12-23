pub mod config;
pub mod link;
pub mod runtime;
pub mod verification;

use crate::{
    api::ApiError,
    docker,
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
        "../../../../../protocols/profinet/profinet_target/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/profinet/profinet_target/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "profinet_target",
        protocol: "profinet",
        role: Kind::Service,
        name: "PROFINET DCP/PTCP Target",
    },
    page: "profinet_target",
    service: Some(|| {
        crate::model::Instance::new("profinet-demo".into(), config::ProfinetConfig::default())
    }),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke,
    describe,
};

impl ManagedConfig for config::ProfinetConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;

    fn validate(&self) -> anyhow::Result<()> {
        config::ProfinetConfig::validate(self)
    }

    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::ProfinetConfig::patch(self, value)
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
        _deployment: &'a str,
        _instance: &'a str,
        _source_id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async {
            anyhow::bail!(
                "PROFINET readiness requires exact source, native store receipt and manager settings"
            )
        })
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
        Box::pin(async { anyhow::bail!("PROFINET preflight requires manager settings") })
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
    d["implementation"] =
        json!("Native p-net 0.2.0 DCP and simultaneous software PTCP no-FollowUp/FollowUp nodes");
    d["supported_transports"] = json!(["ETHERNET"]);
    d["wire_profiles"] = json!(["pnet-dcp-ptcp-lab-v1"]);
    d["supported_features"] = json!([
        "native DCP persistent store",
        "three concurrent actual MAC nodes",
        "software PTCP N/F and eleven finite FollowUp scenarios",
        "same-image disposable client and external tools",
        "private TCP 18087 read-only observer"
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
                "ptcp_n": {"mac": "02:00:00:00:86:21", "scenario": {"mode": "good"}},
                "ptcp_f": {"mac": "02:00:00:00:86:22", "scenario": {"mode": "good"}, "truncated_follow_up_size": 37}
            }),
            json!({"method": "ALL", "path": config::PATH}),
        )
        .await?;
        result["requests"]["runtime"] = json!({"operation": "runtime", "input": null});
        result["requests"]["interfaces"] = json!({"operation": "interfaces", "input": null});
        if let Some(instance_id) = result["workspace"]["id"].as_str().map(str::to_owned) {
            result["connection"] = match tokio::time::timeout(
                Duration::from_secs(5),
                profinet_connection_for_instance(&manager, &instance_id),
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

pub fn verification_spec(config: &config::ProfinetConfig) -> Value {
    let budget = config.test_budget("ALL").ok();
    json!({
        "cases": config::CASES,
        "paths": [config::PATH],
        "path_label": "三节点套件",
        "test_budget": {
            "available": budget.is_some(),
            "budget": budget
        }
    })
}

fn connection_basic(config: &config::ProfinetConfig, image: Option<&str>) -> Value {
    json!({
        "transport": "ETHERNET",
        "role": "native-dcp-and-two-software-ptcp-nodes",
        "link_mode": config.link.mode(),
        "wire_profile": config.wire_profile,
        "link": config.link,
        "nodes": {
            "dcp": config.dcp,
            "ptcp_n": config.ptcp_n,
            "ptcp_f": config.ptcp_f
        },
        "test_peer_mac": config.test_peer_mac,
        "access": {"available": false, "reason": "workspace is not running"},
        "external_peer": Value::Null,
        "tool_commands": [],
        "image": image,
        "commands": [
            "plabctl describe profinet_target",
            "printf '%s\\n' '{\"operation\":\"runtime\",\"input\":null}' | plabctl invoke profinet_target --input -",
            "printf '%s\\n' '{\"operation\":\"verification.start\",\"input\":{\"method\":\"ALL\",\"path\":\"suite\"}}' | plabctl invoke profinet_target --input -"
        ],
        "notes": [
            "DCP is native p-net 0.2.0; PTCP N/F are simultaneous autonomous software nodes",
            "Initial station/IP settings apply only to a new native store; current and permanent values remain authoritative",
            "ALL is read-only 24 checks / 26 requests; Sync/Announce have no wire ACK",
            "Source stop retains native storage; a data network with external endpoints remains for later cleanup",
            "No cyclic PLC IO, IRT, host clock changes, hardware precision or PI certification is claimed"
        ]
    })
}

async fn profinet_connection_for_instance(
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
            ProtocolConfig::Profinet(c) => c.clone(),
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
    let mut external = Value::Null;
    let mut tools = vec![];
    if access["available"] == true
        && let Some(cid) = source.as_deref()
        && let Ok(raw) = docker::cmd(&["inspect", cid]).await
        && let Ok(metadata) = serde_json::from_str::<Vec<Value>>(&raw)
        && let Some(first) = metadata.first()
        && let Some(actual_image) = first["Image"].as_str()
        && let Some(veth_name) = access["host_veth"]["name"].as_str()
        && let Some(veth_mac) = access["host_veth"]["mac"].as_str()
        && let Some(mgmt_name) = access["management_network"]["name"].as_str()
        && let Some(observer_ip) =
            first["NetworkSettings"]["Networks"][mgmt_name]["IPAddress"].as_str()
        && let Some(data_net_id) = access["data_network"]["id"].as_str()
        && let Ok(cfg_args) = config::config_args(&config)
    {
        let mut argv = vec![
            "docker".to_owned(),
            "run".into(),
            "--rm".into(),
            "--pull".into(),
            "never".into(),
            "--network".into(),
            "host".into(),
            "--user".into(),
            "0:0".into(),
            "--cap-drop".into(),
            "ALL".into(),
            "--cap-add".into(),
            "NET_RAW".into(),
            "--entrypoint".into(),
            "python3".into(),
            actual_image.into(),
            "-u".into(),
            "/opt/protocol-target-lab/client.py".into(),
        ];
        argv.extend(cfg_args);
        argv.extend([
            "--interface".into(),
            veth_name.into(),
            "--peer-mac".into(),
            veth_mac.into(),
            "--observer-host".into(),
            observer_ip.into(),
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
        external = json!({
            "argv": argv,
            "requires": [
                "Read runtime via plabctl invoke profinet_target --input '{\"operation\":\"runtime\",\"input\":null}' and replace boot_id/runtime_id placeholders with current exact source values",
                "Run on the manager host with this actual host-side veth and its actual MAC; reread access after source recreation",
                "Use the exact immutable source image; the client has only NET_RAW and does not configure the interface"
            ],
            "notes": [
                "This external-client path uses the existing host-side veth, not a copied virtual MAC",
                "Arbitrary external tool containers may join the data network and do not make source health fail",
                "Management network is reserved for the source and exact-owned built-in peers; do not attach external tools there"
            ]
        });
        tools.push(json!({
            "label": "任意外部协议工具（替换镜像和命令）",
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
    base["external_peer"] = external;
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
            Some(ProtocolConfig::Profinet(config)) => config.clone(),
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
            match profinet_connection_for_instance(&manager, &id).await {
                Ok(data) => json!({"kind": "result", "data": data}),
                Err(e) => json!({"kind": "rejected", "data": {"message": e.1}}),
            }
        });
    }
    managed::invoke_managed_role(manager, entry, operation, input)
}
