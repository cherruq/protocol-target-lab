//! Disposable same-image RFC 1058 RIPv1 / RFC 2453 RIPv2 verification peer.
use super::{
    config::{
        BIRD_VERSION, CLEANUP_BUDGET_SECS, EXECUTION_BUDGET_SECS, RipCommonConfig, RipSpec,
        check_expected_report_count, config_args, image_schemas_match, require_no_secret_leak,
        validate_method,
    },
    link,
};
use crate::{
    docker,
    framework::Failure,
    shared::verification_client::MethodPathRequest,
    storage::Settings,
    testing::{TestRun, replace_network_arg},
};
use anyhow::{Context, Result, bail};
use serde_json::Value;

pub const REPORT_LIMIT: u64 = 262_144;
pub const STDERR_LIMIT: usize = 65_536;
pub const LIMITS: (u64, u64) = (REPORT_LIMIT, EXECUTION_BUDGET_SECS);
pub const CLEANUP_TIMEOUT_SECS: u64 = CLEANUP_BUDGET_SECS;

pub struct RipVerificationState {
    method: String,
    before_id: Value,
    before_image: Value,
    pid: Value,
    start: Value,
    before_state: Value,
}

pub fn validate(spec: &RipSpec, config: &RipCommonConfig, request: &Value) -> Result<()> {
    config.validate(spec)?;
    let parsed = MethodPathRequest::parse(request)?;
    if parsed.path != spec.path {
        return Err(Failure::invalid_input(format!(
            "config.test: choose {} path",
            spec.path
        )));
    }
    validate_method(spec, config, &parsed.method)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn preflight_with_settings(
    spec: &RipSpec,
    config: &RipCommonConfig,
    settings: &Settings,
    request: &Value,
    metadata: &Value,
    resource: &Value,
    image_id: &str,
    deployment: &str,
) -> Result<()> {
    validate(spec, config, request)?;
    if !image_schemas_match(&metadata["Config"]["Labels"])
        || !image_schemas_match(&resource["Config"]["Labels"])
    {
        return Err(Failure::conflict(
            "config.test: RIP source and peer require matching rip schema and BIRD version labels; restart explicitly",
        ));
    }
    if resource["Image"] != image_id {
        return Err(Failure::conflict(
            "config.test: RIP peer image differs from actual source; restart explicitly",
        ));
    }
    let instance_id = resource["Config"]["Labels"][docker::INSTANCE]
        .as_str()
        .context("missing instance")?;
    let source_id = docker::container_id(resource)?;
    link::snapshot(spec, settings, deployment, instance_id, &source_id, config).await?;
    link::client_preflight(spec, settings, deployment, instance_id, &source_id, config).await?;
    Ok(())
}

pub async fn prepare_with_settings(
    spec: &RipSpec,
    config: &RipCommonConfig,
    settings: &Settings,
    run: &TestRun,
    deployment: &str,
    image: &str,
    args: &mut Vec<String>,
) -> Result<RipVerificationState> {
    let parsed = MethodPathRequest::parse(&run.request)?;
    let before = docker::owned(deployment, Some(&run.instance_id)).await?;
    if before.len() != 1
        || before[0]["Image"] != image
        || docker::container_id(&before[0])? != run.source_container_id
    {
        bail!("RIP source identity changed before peer creation");
    }
    let state = link::snapshot(
        spec,
        settings,
        deployment,
        &run.instance_id,
        &run.source_container_id,
        config,
    )
    .await?;
    let view = link::client_preflight(
        spec,
        settings,
        deployment,
        &run.instance_id,
        &run.source_container_id,
        config,
    )
    .await?;
    let runtime_id = state["runtime_id"]
        .as_str()
        .context("RIP runtime ID missing")?;
    let boot_id = state["boot_id"].as_str().context("RIP boot ID missing")?;
    replace_network_arg(args, format!("name={}", view.management_id))?;
    args.extend([
        "--network".into(),
        format!("name={},ip={}", view.data_id, config.peer_ip),
        "--label".into(),
        format!("{}={}", link::TEST_SOURCE, run.source_container_id),
        "--label".into(),
        format!("{}={runtime_id}", link::PARENT_NONCE),
        "--read-only".into(),
        "--user".into(),
        "0:0".into(),
        "--cap-drop".into(),
        "ALL".into(),
        "--cap-add".into(),
        "NET_BIND_SERVICE".into(),
        "--ipc".into(),
        "private".into(),
        image.into(),
        format!("/opt/protocol-target-lab/{}", spec.verify_entry),
    ]);
    args.extend(config_args(spec, config)?);
    args.extend([
        "--observer-host".into(),
        view.observer_host,
        "--observer-port".into(),
        spec.observer_port.to_string(),
        "--expected-boot-id".into(),
        boot_id.into(),
        "--expected-runtime-id".into(),
        runtime_id.into(),
        "--method".into(),
        parsed.method.clone(),
        "--path".into(),
        parsed.path,
    ]);
    Ok(RipVerificationState {
        method: parsed.method,
        before_id: before[0]["Id"].clone(),
        before_image: before[0]["Image"].clone(),
        pid: before[0]["State"]["Pid"].clone(),
        start: before[0]["State"]["StartedAt"].clone(),
        before_state: state,
    })
}

pub fn validate_report(
    spec: &RipSpec,
    config: &RipCommonConfig,
    report: &Value,
    method: &str,
) -> Result<()> {
    let checks = report["checks"]
        .as_array()
        .context("RIP report checks missing")?;
    let expected_checks = check_expected_report_count(spec, config, method);
    if !report["passed"].is_boolean()
        || report["protocol"] != "rip"
        || report["rip_version"] != spec.rip_version
        || checks.len() > expected_checks
        || checks.iter().any(|v| !v["passed"].is_boolean())
    {
        bail!("invalid RIP report contract");
    }
    let summary = &report["summary"];
    for k in ["total", "passed", "failed", "tx_packets", "rx_packets"] {
        if !summary[k].is_u64() {
            bail!("RIP report summary count missing: {k}");
        }
    }
    let pass = checks.iter().filter(|v| v["passed"] == true).count();
    if summary["total"] != checks.len()
        || summary["passed"] != pass
        || summary["failed"] != checks.len() - pass
    {
        bail!("RIP report check counts inconsistent");
    }
    if report["passed"] == true && (checks.len() != expected_checks || pass != checks.len()) {
        bail!("RIP empty or partial checks cannot pass");
    }
    require_no_secret_leak(spec, config, report)?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn confirm_with_settings(
    state: RipVerificationState,
    spec: &RipSpec,
    config: &RipCommonConfig,
    settings: &Settings,
    run: &TestRun,
    deployment: &str,
    target: &[Value],
    report: &mut Value,
) {
    let RipVerificationState {
        method,
        before_id,
        before_image,
        pid,
        start,
        before_state,
    } = state;
    report["scope"] = format!(
        "isolated dual-bridge owned-data-l2 {} verification against real BIRD {BIRD_VERSION}",
        spec.rfc_label
    )
    .into();
    if let Err(err) = validate_report(spec, config, report, &method) {
        report["passed"] = false.into();
        report["contract_error"] = format!("{err:#}").into();
    }
    let observed = link::snapshot(
        spec,
        settings,
        deployment,
        &run.instance_id,
        &run.source_container_id,
        config,
    )
    .await;
    let unchanged = target.len() == 1
        && target[0]["Id"] == before_id
        && target[0]["Image"] == before_image
        && target[0]["State"]["Pid"] == pid
        && target[0]["State"]["StartedAt"] == start
        && observed.as_ref().is_ok_and(|after| {
            ["boot_id", "runtime_id", "config_sha256", "interfaces"]
                .iter()
                .all(|k| after[k] == before_state[k])
        });
    if !unchanged {
        report["passed"] = false.into();
        if report["error"].is_null() {
            report["error"] = "RIP source identity or packet link changed during testing".into();
        }
        report["source_verification_error"] = observed
            .err()
            .map(|e| format!("{e:#}"))
            .unwrap_or_else(|| "RIP source identity or packet link changed during testing".into())
            .into();
    }
}
