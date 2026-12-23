use super::{
    config::{
        CASES, CLEANUP_BUDGET_MS, EXECUTION_BUDGET_MS, IgmpConfig, OBSERVER_PORT, PATH,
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

const PROGRESS_PREFIX: &[u8] = b"PLAB_IGMP_PROGRESS ";
const REPORT_LIMIT: u64 = 512 * 1024;
const STDERR_LIMIT: usize = 256 * 1024;

pub struct IgmpVerification {
    before_image: Value,
    pid: Value,
    start: Value,
    before_state: Value,
}

fn parse_progress(
    line: &[u8],
    config: &IgmpConfig,
    run_id: &str,
    previous: Option<&Value>,
) -> Result<Option<Value>> {
    if !line.starts_with(PROGRESS_PREFIX) {
        return Ok(None);
    }
    let v: Value = serde_json::from_slice(&line[PROGRESS_PREFIX.len()..])
        .context("invalid IGMP client progress JSON")?;
    if v["schema_version"] != 1
        || v["test_run_id"] != run_id
        || !v["phase"].as_str().is_some_and(|p| {
            [
                "warmup",
                "general-query",
                "group-query",
                "cleanup",
                "complete",
                "failed",
            ]
            .contains(&p)
        })
        || (!v["round"].is_null() && !matches!(v["round"].as_u64(), Some(1 | 2)))
    {
        bail!("invalid IGMP client progress identity/phase");
    }
    for key in [
        "sequence",
        "queries_sent",
        "reports_matched",
        "prequery_reports",
        "warmup_remaining_upper_ms",
        "elapsed_ms",
        "remaining_ms",
    ] {
        if v[key].as_u64().is_none() {
            bail!("invalid IGMP client progress counter {key}");
        }
    }
    for key in ["groups_expected", "groups_covered"] {
        let groups = v[key].as_array().context("invalid IGMP progress groups")?;
        let mut seen = std::collections::HashSet::new();
        if groups.len() > 16
            || groups.iter().any(|g| {
                g.as_str()
                    .is_none_or(|s| !config.groups.iter().any(|item| item == s) || !seen.insert(s))
            })
        {
            bail!("invalid IGMP progress group scope");
        }
    }
    if let Some(old) = previous {
        if v["sequence"].as_u64() <= old["sequence"].as_u64() {
            bail!("IGMP progress sequence did not advance");
        }
        for key in [
            "queries_sent",
            "reports_matched",
            "prequery_reports",
            "elapsed_ms",
        ] {
            if v[key].as_u64() < old[key].as_u64() {
                bail!("IGMP progress counter regressed");
            }
        }
    }
    Ok(Some(v))
}

fn query_epoch_still_eligible(before: &Value, after: &Value) -> bool {
    before["testability"]["available"] == true
        && after["testability"]["available"] == true
        && after["boot_id"] == before["boot_id"]
        && after["runtime_id"] == before["runtime_id"]
        && after["config_sha256"] == before["config_sha256"]
}

impl ManagedVerification for IgmpVerification {
    type Config = IgmpConfig;
    const LIMITS: (u64, u64) = (REPORT_LIMIT, EXECUTION_BUDGET_MS / 1000);
    const STDERR_LIMIT: usize = STDERR_LIMIT;
    const STRICT_STDERR: bool = true;
    const CLEANUP_TIMEOUT_SECS: u64 = CLEANUP_BUDGET_MS / 1000;

    fn validate(config: &Self::Config, request: &Value) -> Result<()> {
        let parsed = MethodPathRequest::parse(request)?;
        if parsed.path != PATH || !CASES.contains(&parsed.method.as_str()) {
            return Err(Failure::invalid_input(
                "config.test: choose IGMP GENERAL_QUERY/GROUP_QUERY/ALL and membership path",
            ));
        }
        config.rounds(&parsed.method)?;
        Ok(())
    }

    fn preflight<'a>(
        _: &'a Self::Config,
        _: &'a Value,
        _: &'a Value,
        _: &'a Value,
        _: &'a str,
        _: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { bail!("IGMP verification preflight requires manager settings") })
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
                    "config.test: IGMP source and peer require matching igmp schema image labels; save configuration and restart explicitly",
                ));
            }
            if resource["Image"] != image_id {
                return Err(Failure::conflict(
                    "config.test: IGMP peer image differs from actual source; restart explicitly to apply configured image",
                ));
            }
            let instance_id = resource["Config"]["Labels"][docker::INSTANCE]
                .as_str()
                .context("missing instance")?;
            let source_id = docker::container_id(resource)?;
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
        _: &'a Self::Config,
        _: &'a TestRun,
        _: &'a str,
        _: &'a str,
        _: &'a mut Vec<String>,
    ) -> BoxFuture<'a, Result<Self>> {
        Box::pin(async { bail!("IGMP verification prepare requires manager settings") })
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
                bail!("IGMP actual source changed before peer creation");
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
            replace_network_arg(args, view.network_id.unwrap_or_else(|| "host".into()))?;
            let runtime_id = state["runtime_id"]
                .as_str()
                .context("IGMP source runtime ID missing")?;
            let boot_id = state["boot_id"].as_str().context("IGMP boot ID missing")?;
            args.extend([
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
                view.interface,
                "--source-ip".into(),
                view.source_ip,
                "--target-ip".into(),
                view.target_ip,
                "--target-mac".into(),
                view.target_mac,
                "--observer-host".into(),
                view.observer_host,
                "--observer-port".into(),
                OBSERVER_PORT.to_string(),
                "--expected-boot-id".into(),
                boot_id.into(),
                "--expected-runtime-id".into(),
                runtime_id.into(),
                "--method".into(),
                parsed.method,
                "--path".into(),
                parsed.path,
                "--test-run-id".into(),
                run.id.clone(),
            ]);
            Ok(Self {
                before_image: before[0]["Image"].clone(),
                pid: before[0]["State"]["Pid"].clone(),
                start: before[0]["State"]["StartedAt"].clone(),
                before_state: state,
            })
        })
    }

    fn parse_progress_line(
        &self,
        config: &Self::Config,
        run: &TestRun,
        line: &[u8],
        previous: Option<&Value>,
    ) -> Result<Option<Value>> {
        parse_progress(line, config, &run.id, previous)
    }

    fn confirm<'a>(
        self,
        _: &'a Self::Config,
        _: &'a TestRun,
        _: &'a str,
        _: &'a [Value],
        report: &'a mut Value,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            report["passed"] = false.into();
            report["source_verification_error"] =
                json!("IGMP post-test confirmation requires manager settings");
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
                before_image,
                pid,
                start,
                before_state,
            } = self;
            report["scope"] = json!(
                "same-host disposable native IGMP peer; physical path requires separate actual validation"
            );
            if !report["summary"]["actual_queries"].is_u64()
                || !report["summary"]["actual_reports"].is_u64()
            {
                report["passed"] = false.into();
                report["error"] = json!("invalid IGMP final report summary contract");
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
                && target[0]["Image"] == before_image
                && target[0]["State"]["Pid"] == pid
                && target[0]["State"]["StartedAt"] == start
                && observed
                    .as_ref()
                    .is_ok_and(|after| query_epoch_still_eligible(&before_state, after));
            if !unchanged {
                report["passed"] = false.into();
                if report["error"].is_null() {
                    report["error"] = json!(
                        "IGMP source identity or native query-test eligibility changed during testing"
                    );
                }
                report["source_verification_error"] = json!(
                    observed
                        .err()
                        .map(|error| format!("{error:#}"))
                        .unwrap_or_else(|| {
                            "IGMP source/link identity or native query-test eligibility changed during test"
                                .into()
                        })
                );
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;

    #[test]
    fn igmp_verification_validates_cases_and_membership_path() {
        let base = ProtocolConfig::from(IgmpConfig::default());
        for method in CASES {
            assert!(
                crate::protocols::verification::validate_request(
                    &base,
                    &json!({"method": method, "path": PATH})
                )
                .is_ok(),
                "{method}"
            );
        }
        for request in [
            json!({"method": "UNKNOWN", "path": PATH}),
            json!({"method": "ALL", "path": "arp"}),
            json!({"method": "GENERAL_QUERY", "path": "/membership"}),
            json!({"method": "ALL", "path": PATH, "observer_host": "127.0.0.1"}),
        ] {
            assert!(
                crate::protocols::verification::validate_request(&base, &request).is_err(),
                "{request}"
            );
        }
    }

    #[test]
    fn progress_is_bound_to_same_run_and_monotonic_actual_counters() {
        let config = IgmpConfig::default();
        let run_id = "00000000-0000-4000-8000-000000000019";
        let v = json!({
            "schema_version": 1,
            "test_run_id": run_id,
            "sequence": 1,
            "phase": "warmup",
            "round": null,
            "groups_expected": [],
            "groups_covered": [],
            "queries_sent": 0,
            "reports_matched": 0,
            "prequery_reports": 0,
            "warmup_remaining_upper_ms": 1000,
            "elapsed_ms": 1,
            "remaining_ms": 89999
        });
        let line =
            |val: &Value| [PROGRESS_PREFIX, serde_json::to_vec(val).unwrap().as_slice()].concat();
        assert!(
            parse_progress(&line(&v), &config, run_id, None)
                .unwrap()
                .is_some()
        );
        assert!(parse_progress(&line(&v), &config, run_id, Some(&v)).is_err());
        for (key, bad) in [
            ("test_run_id", json!("another-run")),
            ("queries_sent", json!(true)),
            ("phase", json!("assumed-pass")),
            ("round", json!(3)),
            ("groups_covered", json!(["239.9.9.9"])),
        ] {
            let mut bad_v = v.clone();
            bad_v[key] = bad;
            assert!(
                parse_progress(&line(&bad_v), &config, run_id, None).is_err(),
                "{key}"
            );
        }
        assert!(
            parse_progress(b"non-progress diagnostic", &config, run_id, None)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn late_shared_reference_or_parameter_change_cannot_publish_a_pass() {
        let before = json!({
            "boot_id": "boot",
            "runtime_id": "runtime",
            "config_sha256": "config",
            "testability": {"available": true}
        });
        assert!(query_epoch_still_eligible(&before, &before));
        let mut after = before.clone();
        after["testability"] =
            json!({"available": false, "reason": "shared or changed native state"});
        assert!(!query_epoch_still_eligible(&before, &after));
        for key in ["boot_id", "runtime_id", "config_sha256"] {
            let mut changed = before.clone();
            changed[key] = "changed".into();
            assert!(!query_epoch_still_eligible(&before, &changed));
        }
    }
}
