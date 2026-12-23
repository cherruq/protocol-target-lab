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
        "../../../../../protocols/igmp/igmp_member/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/igmp/igmp_member/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "igmp_member",
        protocol: "igmp",
        role: Kind::Service,
        name: "IGMP Member",
    },
    page: "igmp_member",
    service: Some(|| {
        crate::model::Instance::new("igmp-demo".into(), config::IgmpConfig::default())
    }),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke,
    describe,
};

impl ManagedConfig for config::IgmpConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;

    fn validate(&self) -> anyhow::Result<()> {
        config::IgmpConfig::validate(self)
    }

    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::IgmpConfig::patch(self, value)
    }

    fn connection(&self) -> Value {
        connection_basic(self)
    }

    fn connection_with_context(
        &self,
        settings: &Settings,
        deployment: &str,
        instance: &str,
    ) -> anyhow::Result<Value> {
        connection(self, settings, deployment, instance)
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
                "IGMP readiness requires exact source, actual native membership and manager settings"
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
        Box::pin(async { anyhow::bail!("IGMP preflight requires manager settings") })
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
        previous: Option<&'a Self>,
    ) -> BoxFuture<'a, anyhow::Result<StartPlan>> {
        Box::pin(runtime::prepare_start(
            self, settings, deployment, instance, previous,
        ))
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
        settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::on_start_failure(
            self, settings, deployment, instance,
        ))
    }

    fn cleanup_after_stop<'a>(
        &'a self,
        settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::cleanup_after_stop(
            self, settings, deployment, instance,
        ))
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
    d["implementation"] = json!("Persistent native Linux kernel IPv4 multicast member");
    d["supported_transports"] = json!(["IGMP"]);
    d["wire_profiles"] = json!(["linux-kernel-igmp-v2"]);
    d["supported_features"] = json!([
        "persistent native kernel membership",
        "actual General/Group Query verification",
        "owned bridge, existing interface or owned kernel VXLAN",
        "private TCP 18088 read-only observer"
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
            json!({"groups": ["239.192.19.1", "239.192.19.2"]}),
            json!({"method": "ALL", "path": config::PATH}),
        )
        .await?;
        result["requests"]["runtime"] = json!({"operation": "runtime", "input": null});
        result["requests"]["interfaces"] = json!({"operation": "interfaces", "input": null});
        Ok(result)
    })
}

pub fn verification_spec(config: &config::IgmpConfig) -> Value {
    let rounds = config.rounds("ALL").unwrap_or(4);
    json!({
        "cases": config::CASES,
        "paths": [config::PATH],
        "path_label": "内核成员",
        "case_labels": {
            "GENERAL_QUERY": "通用查询全组验证（GENERAL_QUERY · 2 轮）",
            "GROUP_QUERY": "特定组首组验证（GROUP_QUERY · 2 轮）",
            "ALL": "全量查询验证（ALL · 4 项）"
        },
        "test_budget": {
            "available": true,
            "budget": {
                "client_total_ms": config::CLIENT_BUDGET_MS,
                "manager_total_ms": config::MANAGER_BUDGET_MS,
                "manager_execution_ms": config::EXECUTION_BUDGET_MS,
                "cleanup_reserve_ms": config::CLEANUP_BUDGET_MS,
                "round_ms": 12000,
                "rounds": rounds,
                "expected_general_reports": config.groups.len() * 2,
                "expected_group_reports": 2
            },
            "notes": [
                "Actual runtime warmup and other references are checked before creating the peer",
                "Query and Report counts differ with multiple groups"
            ]
        }
    })
}

fn external_peer_template(c: &config::IgmpConfig) -> anyhow::Result<Value> {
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
        "--source-ip".into(),
        "<actual-peer-primary-ipv4>".into(),
        "--target-ip".into(),
        "<runtime.interface.primary_ipv4>".into(),
        "--target-mac".into(),
        "<runtime.interface.mac>".into(),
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
            "Record actual running source Image/CID/boot/runtime/interface using plabctl invoke igmp_member --input '{\"operation\":\"runtime\",\"input\":null}'; use that immutable source image on the counterpart",
            "Explicitly select the counterpart existing UP Ethernet interface with exactly one primary IPv4; never copy the target interface name implicitly",
            "Replace every placeholder and establish only the private read-only observer forward",
            "Peer must not IP_ADD_MEMBERSHIP on target groups; existing members/queriers can legitimately affect reports",
            "Recheck original source identities after testing and stop only the task-owned forward"
        ],
        "notes": [
            "Manual command template; Web never SSH-executes commands on the counterpart",
            "IGMP Queries and native Reports traverse the actual interface; only private observation uses the forward",
            "90s global client budget includes conservative startup warmup and 12s per query round; no transaction ID or unique causal claim"
        ]
    }))
}

fn connection_basic(c: &config::IgmpConfig) -> Value {
    json!({
        "transport": "IGMP",
        "role": "persistent-linux-kernel-member",
        "link_mode": c.link.mode(),
        "link": c.link,
        "groups": c.groups,
        "query_profile": c.query_profile,
        "external_peer": external_peer_template(c).unwrap_or(Value::Null),
        "peer_helper": Value::Null,
        "commands": [
            "plabctl describe igmp_member",
            "printf '%s\\n' '{\"operation\":\"runtime\",\"input\":null}' | plabctl invoke igmp_member --input -",
            "printf '%s\\n' '{\"operation\":\"verification.start\",\"input\":{\"method\":\"ALL\",\"path\":\"membership\"}}' | plabctl invoke igmp_member --input -"
        ],
        "client_execution": {
            "role": "query-sender/native-report-observer",
            "bridge": "Distinct actual source and disposable peer endpoints on new owned internal Docker bridge",
            "host": "Explicit different peer_interface required for builtin; null means external client",
            "owned_vxlan": "Typed root helper for new project-owned devices; peer setup is explicit",
            "observer": format!("Private {}, unpublished on bridge or loopback only on host", config::OBSERVER_PORT)
        },
        "notes": [
            "Real Linux kernel memberships persist until own socket close; wrapper never synthesizes Report or ACK",
            "Host Linux kernel is shared; container network namespace is not a guest kernel",
            "IGMP is IPv4 protocol 2 with no application TCP/UDP endpoint",
            "General Query checks all configured groups twice; Group Query checks first group twice; query/report/check counts are separate",
            "Actual warmup upper bound, version compatibility and other references can make testing unavailable without changing runtime membership",
            "Existing physical interfaces/global defaults/routes/firewalls are read-only; only new owned helper devices are configured"
        ]
    })
}

pub fn connection(
    c: &config::IgmpConfig,
    settings: &Settings,
    deployment: &str,
    instance: &str,
) -> anyhow::Result<Value> {
    let mut result = connection_basic(c);
    result["image"] = json!(settings.image_for(MODULE.entry.role_id));
    result["external_peer"] = external_peer_template(c)?;
    if matches!(c.link, config::Link::OwnedVxlan { .. }) {
        let mut spec = c.helper_spec(deployment, instance, Some("peer0"))?;
        spec["link"]["outer_interface"] = "<peer-underlay-interface>".into();
        let spec_json = serde_json::to_string(&spec)?;
        let argv = |action: &str| {
            json!([
                "sudo",
                "python3",
                "-I",
                "protocols/igmp/igmp_member/worker/igmp_link.py",
                action,
                "--spec-json",
                spec_json
            ])
        };
        result["peer_helper"] = json!({
            "spec": spec,
            "start_argv": argv("start"),
            "status_argv": argv("status"),
            "stop_argv": argv("stop"),
            "requires": [
                "Replace peer-underlay-interface with the actual local counterpart underlay; target and counterpart names need not match",
                "Verify actual local/remote underlay IPv4, free carrier UDP/VNI and non-overlapping inner prefix",
                "Use returned ready helper interface as client peer-interface; no manual existing-device reuse",
                "Stop client before helper stop; remove only matching project-owned device"
            ],
            "notes": [
                "Typed local root helper creates only a new owned kernel VXLAN device and its automatic routes",
                "Carrier UDP is not an IGMP application port",
                "Builtin verification needs a matching actual peer helper receipt on this same host; otherwise run the external template"
            ]
        });
    }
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
            Some(ProtocolConfig::Igmp(config)) => config.clone(),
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
