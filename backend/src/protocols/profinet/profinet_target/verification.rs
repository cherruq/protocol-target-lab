//! Disposable same-image PROFINET peer; source TX submission and actual peer reception remain distinct.
use super::{
    config::{
        CLEANUP_BUDGET_SECS, EXECUTION_BUDGET_SECS, OBSERVER_PORT, PATH, ProfinetConfig,
        config_args, image_schemas_match,
    },
    link,
};
use crate::{
    docker,
    framework::Failure,
    shared::{managed::ManagedVerification, verification_client::MethodPathRequest},
    storage::Settings,
    testing::{TestRun, replace_network_arg},
};
use anyhow::{Context, Result, bail};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

const REPORT_LIMIT: u64 = 524_288;
const STDERR_LIMIT: usize = 65_536;

pub struct ProfinetVerification {
    method: String,
    before_id: Value,
    before_image: Value,
    pid: Value,
    start: Value,
    before_state: Value,
}

fn validate_report(report: &Value, method: &str, c: &ProfinetConfig) -> Result<()> {
    let checks = report["checks"]
        .as_array()
        .context("PROFINET report checks missing")?;
    let budget = c.test_budget(method)?;
    if !report["passed"].is_boolean()
        || report["protocol"] != "profinet"
        || report["wire_profile"] != "pnet-dcp-ptcp-lab-v1"
        || checks.len() > budget.checks as usize
        || checks.iter().any(|v| !v["passed"].is_boolean())
    {
        bail!("invalid PROFINET report contract");
    }
    let summary = &report["summary"];
    for k in [
        "actual_requests",
        "actual_responses",
        "matched_responses",
        "other_node_responses",
        "unexpected_responses",
    ] {
        if !summary[k].is_u64() {
            bail!("PROFINET report actual count missing: {k}");
        }
    }
    let pass = checks.iter().filter(|v| v["passed"] == true).count();
    if summary["total"] != checks.len()
        || summary["passed"] != pass
        || summary["failed"] != checks.len() - pass
    {
        bail!("PROFINET report check counts inconsistent");
    }
    if report["passed"] == true {
        if checks.len() != budget.checks as usize || pass != checks.len() {
            bail!("PROFINET empty/partial checks cannot pass");
        }
        let actual_requests = summary["actual_requests"]
            .as_u64()
            .context("PROFINET actual_requests missing")?;
        if method.starts_with("DCP_WRITE_") {
            if report["restoration_complete"] != true || actual_requests < 4 {
                bail!(
                    "PROFINET temporary write cannot pass without actual transaction and complete restoration"
                );
            }
        } else if actual_requests != budget.actual_requests {
            bail!("PROFINET passed report request count mismatch");
        }
        let response = summary["actual_responses"]
            .as_u64()
            .context("PROFINET actual_responses missing")?;
        let accounted = [
            "matched_responses",
            "other_node_responses",
            "unexpected_responses",
        ]
        .into_iter()
        .try_fold(0u64, |n, k| {
            let value = summary[k]
                .as_u64()
                .with_context(|| format!("PROFINET summary count missing: {k}"))?;
            n.checked_add(value)
                .context("PROFINET response count overflow")
        })?;
        if response != accounted || summary["unexpected_responses"] != 0 {
            bail!("PROFINET response accounting does not cover actual incoming frames");
        }
        if let Some((matched, other)) = expected_reply_counts(method, c)
            && (summary["matched_responses"] != matched
                || summary["other_node_responses"] != other
                || response != matched + other)
        {
            bail!(
                "PROFINET passed response counts do not match selected methods and applied role faults"
            );
        }
    }
    Ok(())
}

fn expected_reply_counts(method: &str, c: &ProfinetConfig) -> Option<(u64, u64)> {
    let n = if c.ptcp_n.scenario.mode() == "old-seq-first" {
        2
    } else {
        1
    };
    let f = match c.ptcp_f.scenario.mode() {
        "old-seq-first" => 4,
        "missing-follow-up" => 1,
        _ => 2,
    };
    match method {
        "ALL" => Some((14 + 2 * n + 2 * f, 2 * n + 2 * f)),
        "DCP_READ" => Some((14, 0)),
        "DCP_SIGNAL" => Some((2, 0)),
        "PTCP_N_DELAY" => Some((2 * n, 2 * f)),
        "PTCP_F_DELAY" => Some((2 * f, 2 * n)),
        "PTCP_SYNC" | "PTCP_SYNC_FOLLOW_UP" | "PTCP_ANNOUNCE" => Some((0, 0)),
        _ => None,
    }
}

impl ManagedVerification for ProfinetVerification {
    type Config = ProfinetConfig;
    const LIMITS: (u64, u64) = (REPORT_LIMIT, EXECUTION_BUDGET_SECS);
    const STDERR_LIMIT: usize = STDERR_LIMIT;
    const STRICT_STDERR: bool = true;
    const CLEANUP_TIMEOUT_SECS: u64 = CLEANUP_BUDGET_SECS;

    fn validate(config: &Self::Config, request: &Value) -> Result<()> {
        let parsed = MethodPathRequest::parse(request)?;
        if parsed.path != PATH {
            return Err(Failure::invalid_input("config.test: choose suite path"));
        }
        config.test_budget(&parsed.method)?;
        Ok(())
    }

    fn preflight<'a>(
        _config: &'a Self::Config,
        _request: &'a Value,
        _metadata: &'a Value,
        _resource: &'a Value,
        _image: &'a str,
        _deployment: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { bail!("PROFINET verification preflight requires manager settings") })
    }

    fn preflight_with_settings<'a>(
        config: &'a Self::Config,
        settings: &'a Settings,
        request: &'a Value,
        metadata: &'a Value,
        resource: &'a Value,
        image_id: &'a str,
        deployment: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let parsed = MethodPathRequest::parse(request)?;
            if !image_schemas_match(&metadata["Config"]["Labels"])
                || !image_schemas_match(&resource["Config"]["Labels"])
            {
                return Err(Failure::conflict(
                    "config.test: PROFINET source and peer require matching profinet schema and ABI image labels; restart explicitly",
                ));
            }
            if resource["Image"] != image_id {
                return Err(Failure::conflict(
                    "config.test: PROFINET client image differs from actual source; restart explicitly",
                ));
            }
            let instance_id = resource["Config"]["Labels"][docker::INSTANCE]
                .as_str()
                .context("missing instance")?;
            let source_id = docker::container_id(resource)?;
            link::snapshot(settings, deployment, instance_id, &source_id, config).await?;
            link::client_preflight(
                settings,
                deployment,
                instance_id,
                &source_id,
                config,
                &parsed.method,
            )
            .await?;
            Ok(())
        })
    }

    fn prepare<'a>(
        _config: &'a Self::Config,
        _run: &'a TestRun,
        _deployment: &'a str,
        _image: &'a str,
        _args: &'a mut Vec<String>,
    ) -> BoxFuture<'a, Result<Self>> {
        Box::pin(async { bail!("PROFINET verification prepare requires manager settings") })
    }

    fn prepare_with_settings<'a>(
        config: &'a Self::Config,
        settings: &'a Settings,
        run: &'a TestRun,
        deployment: &'a str,
        image: &'a str,
        args: &'a mut Vec<String>,
    ) -> BoxFuture<'a, Result<Self>> {
        Box::pin(async move {
            let parsed = MethodPathRequest::parse(&run.request)?;
            let before = docker::owned(deployment, Some(&run.instance_id)).await?;
            if before.len() != 1
                || before[0]["Image"] != image
                || docker::container_id(&before[0])? != run.source_container_id
            {
                bail!("PROFINET source identity changed before peer creation");
            }
            let state = link::snapshot(
                settings,
                deployment,
                &run.instance_id,
                &run.source_container_id,
                config,
            )
            .await?;
            let view = link::client_preflight(
                settings,
                deployment,
                &run.instance_id,
                &run.source_container_id,
                config,
                &parsed.method,
            )
            .await?;
            let runtime_id = state["runtime_id"]
                .as_str()
                .context("PROFINET runtime ID missing")?;
            let boot_id = state["boot_id"]
                .as_str()
                .context("PROFINET boot ID missing")?;
            replace_network_arg(args, format!("name={}", view.management_id))?;
            args.extend([
                "--network".into(),
                format!("name={},mac-address={}", view.data_id, config.test_peer_mac),
                "--label".into(),
                format!("{}={}", link::TEST_SOURCE, run.source_container_id),
                "--label".into(),
                format!("{}={runtime_id}", link::PARENT_NONCE),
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
                image.into(),
                "-u".into(),
                "/opt/protocol-target-lab/client.py".into(),
            ]);
            args.extend(config_args(config)?);
            args.extend([
                "--interface".into(),
                "auto".into(),
                "--observer-host".into(),
                view.observer_host,
                "--observer-port".into(),
                OBSERVER_PORT.to_string(),
                "--expected-boot-id".into(),
                boot_id.into(),
                "--expected-runtime-id".into(),
                runtime_id.into(),
                "--method".into(),
                parsed.method.clone(),
                "--path".into(),
                parsed.path,
            ]);
            Ok(Self {
                method: parsed.method,
                before_id: before[0]["Id"].clone(),
                before_image: before[0]["Image"].clone(),
                pid: before[0]["State"]["Pid"].clone(),
                start: before[0]["State"]["StartedAt"].clone(),
                before_state: state,
            })
        })
    }

    fn confirm<'a>(
        self,
        _config: &'a Self::Config,
        _run: &'a TestRun,
        _deployment: &'a str,
        _target: &'a [Value],
        report: &'a mut Value,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            report["passed"] = false.into();
            report["error"] = "PROFINET confirmation requires manager settings".into();
        })
    }

    fn confirm_with_settings<'a>(
        self,
        config: &'a Self::Config,
        settings: &'a Settings,
        run: &'a TestRun,
        deployment: &'a str,
        target: &'a [Value],
        report: &'a mut Value,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let Self {
                method,
                before_id,
                before_image,
                pid,
                start,
                before_state,
            } = self;
            report["scope"] = "same-host disposable L2 client; native DCP and two simultaneous software PTCP nodes; no hardware precision claim".into();
            if let Err(err) = validate_report(report, &method, config) {
                report["passed"] = false.into();
                report["contract_error"] = format!("{err:#}").into();
            }
            let observed = link::snapshot(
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
                    report["error"] =
                        "PROFINET source identity or packet link changed during testing".into();
                }
                report["source_verification_error"] =
                    json!(observed.err().map(|e| format!("{e:#}")).unwrap_or_else(|| {
                        "PROFINET source identity or packet link changed during testing".into()
                    }));
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::profinet::profinet_target::config::Scenario;

    #[test]
    fn empty_partial_and_unaccounted_reports_cannot_pass() {
        let c = ProfinetConfig::default();
        let mut r = json!({
            "protocol": "profinet",
            "wire_profile": "pnet-dcp-ptcp-lab-v1",
            "passed": true,
            "checks": [],
            "summary": {
                "total": 0,
                "passed": 0,
                "failed": 0,
                "actual_requests": 0,
                "actual_responses": 0,
                "matched_responses": 0,
                "other_node_responses": 0,
                "unexpected_responses": 0
            }
        });
        assert!(validate_report(&r, "ALL", &c).is_err());
        r["passed"] = false.into();
        assert!(validate_report(&r, "ALL", &c).is_ok());
        r["checks"] = json!(vec![json!({"passed": true}); 24]);
        r["summary"] = json!({
            "total": 24,
            "passed": 24,
            "failed": 0,
            "actual_requests": 26,
            "actual_responses": 26,
            "matched_responses": 20,
            "other_node_responses": 6,
            "unexpected_responses": 0
        });
        r["passed"] = true.into();
        assert!(validate_report(&r, "ALL", &c).is_ok());
        r["summary"]["actual_responses"] = 27.into();
        assert!(validate_report(&r, "ALL", &c).is_err());
    }

    #[test]
    fn each_applied_fault_has_exact_selected_and_other_node_counts() {
        let mut c = ProfinetConfig::default();
        assert_eq!(expected_reply_counts("ALL", &c), Some((20, 6)));
        c.ptcp_n.scenario = Scenario::OldSeqFirst {};
        assert_eq!(expected_reply_counts("ALL", &c), Some((22, 8)));
        c.ptcp_f.scenario = Scenario::OldSeqFirst {};
        assert_eq!(expected_reply_counts("ALL", &c), Some((26, 12)));
        c.ptcp_f.scenario = Scenario::MissingFollowUp {};
        assert_eq!(expected_reply_counts("PTCP_N_DELAY", &c), Some((4, 2)));
        assert_eq!(expected_reply_counts("PTCP_F_DELAY", &c), Some((2, 4)));
        assert_eq!(
            expected_reply_counts("PTCP_SYNC_FOLLOW_UP", &c),
            Some((0, 0))
        );
    }

    #[test]
    fn temporary_write_requires_restoration_and_minimum_requests() {
        let c = ProfinetConfig::default();
        let mut r = json!({
            "protocol": "profinet",
            "wire_profile": "pnet-dcp-ptcp-lab-v1",
            "passed": true,
            "restoration_complete": false,
            "checks": [{"passed": true}],
            "summary": {
                "total": 1,
                "passed": 1,
                "failed": 0,
                "actual_requests": 4,
                "actual_responses": 4,
                "matched_responses": 4,
                "other_node_responses": 0,
                "unexpected_responses": 0
            }
        });
        assert!(validate_report(&r, "DCP_WRITE_STATION_TEMP", &c).is_err());
        r["restoration_complete"] = true.into();
        assert!(validate_report(&r, "DCP_WRITE_STATION_TEMP", &c).is_ok());
        r["summary"]["actual_requests"] = 3.into();
        assert!(validate_report(&r, "DCP_WRITE_STATION_TEMP", &c).is_err());
    }
}
