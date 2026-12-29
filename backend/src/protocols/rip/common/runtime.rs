use super::{
    config::{
        BIRD_VERSION, RUNTIME_LABEL, RipCommonConfig, RipSpec, config_args, connection_basic,
    },
    link,
};
use crate::{
    api::ApiError,
    framework::registry::Entry,
    manager::{Data, Shared},
    shared::managed::{self, StartPlan},
    storage::Settings,
};
use anyhow::{Context, Result};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use std::time::Duration;

pub fn service_args(
    spec: &RipSpec,
    config: &RipCommonConfig,
    immutable_image: String,
    args: &mut Vec<String>,
) -> Result<()> {
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    args.extend([
        "--read-only".into(),
        "--tmpfs".into(),
        format!("/run/protocol-target-lab:{}", link::RUN_TMPFS),
        "--user".into(),
        "0:0".into(),
        "--cap-drop".into(),
        "ALL".into(),
        "--cap-add".into(),
        "NET_BIND_SERVICE".into(),
        "--cap-add".into(),
        "NET_RAW".into(),
        "--ipc".into(),
        "private".into(),
        "--label".into(),
        format!("{RUNTIME_LABEL}={nonce}"),
        "--env".into(),
        format!("PLAB_RUNTIME_ID={nonce}"),
        immutable_image,
        format!("/opt/protocol-target-lab/{}", spec.worker_entry),
    ]);
    args.extend(config_args(spec, config)?);
    Ok(())
}

pub async fn prepare_start(
    spec: &RipSpec,
    config: &RipCommonConfig,
    settings: &Settings,
    deployment: &str,
    instance: &str,
) -> Result<StartPlan> {
    let res = link::prepare_for_start(spec, settings, deployment, instance, config).await?;
    Ok(StartPlan {
        network: format!("name={}", res.management_id),
        extra_docker_args: vec![
            "--network".into(),
            format!("name={},ip={}", res.data_id, config.router_ip),
        ],
        extra_worker_args: vec![],
    })
}

pub async fn probe(
    spec: &RipSpec,
    config: &RipCommonConfig,
    settings: &Settings,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    link::snapshot(spec, settings, deployment, instance, source_id, config).await?;
    Ok(())
}

pub async fn preflight(
    spec: &RipSpec,
    config: &RipCommonConfig,
    settings: &Settings,
    deployment: &str,
    instance: &str,
    own: Option<&RipCommonConfig>,
    own_id: Option<&str>,
) -> Result<()> {
    link::preflight(spec, settings, deployment, instance, config, own, own_id).await
}

pub async fn on_start_failure(
    spec: &RipSpec,
    settings: &Settings,
    deployment: &str,
    instance: &str,
) -> Result<()> {
    link::cleanup_empty(spec, settings, deployment, instance, false).await
}

pub async fn cleanup_after_stop(
    spec: &RipSpec,
    settings: &Settings,
    deployment: &str,
    instance: &str,
) -> Result<()> {
    link::cleanup_empty(spec, settings, deployment, instance, true).await
}

pub async fn reconcile_running(
    spec: &RipSpec,
    config: &RipCommonConfig,
    settings: &Settings,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    link::snapshot(spec, settings, deployment, instance, source_id, config).await?;
    Ok(())
}

pub fn details(spec: &RipSpec, data: &Data, entry: Entry, image_error: Option<&str>) -> Value {
    let mut d = managed::details(data, entry, image_error);
    d["supported_transports"] = json!(["UDP"]);
    let mut features = vec![
        format!(
            "upstream BIRD {BIRD_VERSION} {} ({}, version only on, protocol kernel omitted)",
            spec.rfc_label, spec.mode_label
        ),
        "isolated owned-data-l2 dual-bridge network with static router_ip (never touches host LAN or kernel routes)".into(),
        "configurable subnet_cidr, router_ip, peer_ip, router_id, update_time, timeout_time, and advertised_routes".into(),
        "live BIRD route table and RIP neighbor inspection via bird.ctl + passive AF_PACKET UDP 520 counters".into(),
        format!(
            "private management TCP {} read-only observer",
            spec.observer_port
        ),
    ];
    if spec.supports_auth {
        features.push(
            "CIDR/VLSM masks (/8../30), 224.0.0.9 multicast, and optional RFC 2453 plaintext authentication (redacted)".into(),
        );
    }
    d["supported_features"] = json!(features);
    d
}

pub fn describe(
    spec: &'static RipSpec,
    manager: Shared,
    entry: Entry,
) -> BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(async move {
        let mut example_patch = json!({
            "subnet_cidr": spec.default_subnet_cidr,
            "router_ip": spec.default_router_ip,
            "peer_ip": spec.default_peer_ip,
            "router_id": spec.default_router_id,
            "update_time": 5,
            "timeout_time": 30,
            "advertised_routes": spec.default_advertised_routes
        });
        if spec.supports_auth
            && let Some(map) = example_patch.as_object_mut()
        {
            map.insert("auth_mode".into(), json!("none"));
        }
        let mut result = managed::describe(
            manager.clone(),
            entry,
            example_patch,
            json!({"method": "ALL", "path": spec.path}),
        )
        .await?;
        result["requests"]["runtime"] = json!({"operation": "runtime", "input": null});
        if let Some(instance_id) = result["workspace"]["id"].as_str().map(str::to_owned) {
            result["connection"] = match tokio::time::timeout(
                Duration::from_secs(5),
                rip_connection_for_instance(spec, &manager, &instance_id),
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

async fn rip_connection_for_instance(
    spec: &RipSpec,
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
        let config = (spec.extract_config)(instance.target_config()).ok_or_else(|| {
            ApiError(
                StatusCode::NOT_FOUND,
                "connection info not implemented for this role".into(),
            )
        })?;
        let source = if instance.status == "running" {
            instance.container_id.clone()
        } else {
            None
        };
        (data.doc.deployment_id.clone(), config, source)
    };
    let image = manager.settings.image_for(spec.role_id);
    let mut base = connection_basic(spec, &config, Some(image));
    let access = link::connection_access(
        spec,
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
            "label": "外部 RIP 对端/模糊测试工具接入隔离数据网桥（替换镜像与命令）",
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
                "NET_BIND_SERVICE",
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
    spec: &RipSpec,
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
        let config = instance
            .applied_config
            .as_ref()
            .and_then(spec.extract_config)
            .ok_or_else(|| {
                ApiError(
                    StatusCode::NOT_FOUND,
                    "runtime state not implemented for this role".into(),
                )
            })?;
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
    let observation = link::snapshot(
        spec,
        &manager.settings,
        &deployment,
        &id,
        &container_id,
        &config,
    )
    .await;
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

pub fn invoke(
    spec: &'static RipSpec,
    manager: Shared,
    entry: Entry,
    operation: String,
    input: Value,
) -> BoxFuture<'static, Value> {
    if operation == "runtime" && input.is_null() {
        return Box::pin(async move {
            let id = match find_instance_id(&manager, entry.role_id).await {
                Ok(id) => id,
                Err(e) => return json!({"kind": "rejected", "data": {"message": e.1}}),
            };
            match runtime_info(spec, State(manager), Path(id)).await {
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
            match rip_connection_for_instance(spec, &manager, &id).await {
                Ok(data) => json!({"kind": "result", "data": data}),
                Err(e) => json!({"kind": "rejected", "data": {"message": e.1}}),
            }
        });
    }
    managed::invoke_managed_role(manager, entry, operation, input)
}
