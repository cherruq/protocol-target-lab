//! Disposable same-image MPLS peer; source TX submission and actual peer reception remain distinct.
use super::{
    config::{
        CLEANUP_BUDGET_SECS, EXECUTION_BUDGET_SECS, MplsConfig, OBSERVER_PORT, PATH, config_args,
        image_schemas_match,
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
use sha2::{Digest, Sha256};

const REPORT_LIMIT: u64 = 512 * 1024;
const STDERR_LIMIT: usize = 65_536;

pub struct MplsVerification {
    method: String,
    before_id: Value,
    before_image: Value,
    pid: Value,
    start: Value,
    before_state: Value,
}

fn validate_report(report: &Value, method: &str, scenario: &str) -> Result<()> {
    let checks = report["checks"]
        .as_array()
        .context("MPLS report checks missing")?;
    let expected = if method == "TX_BOUNDARY" {
        6
    } else if method == "ALL" {
        8
    } else {
        2
    };
    if !report["passed"].is_boolean()
        || report["protocol"] != "mpls"
        || checks.len() > expected
        || checks.iter().any(|v| !v["passed"].is_boolean())
    {
        bail!("invalid MPLS client report contract");
    }
    let requests = report["summary"]["actual_requests"]
        .as_u64()
        .context("invalid MPLS client report contract: actual_requests missing")?;
    let responses = report["summary"]["actual_responses"]
        .as_u64()
        .context("invalid MPLS client report contract: actual_responses missing")?;
    let expected_responses =
        if method == "TX_BOUNDARY" || scenario == "silent" || method == "INVALID_REQUEST" {
            0
        } else if method == "ALL" {
            6
        } else {
            2
        };
    if report["passed"] == true
        && (responses > requests
            || requests
                != if method == "TX_BOUNDARY" {
                    18
                } else {
                    expected as u64
                }
            || responses != expected_responses)
    {
        bail!("MPLS passed report actual packet counts do not match selected case/scenario");
    }
    let v2 = report["verification_schema"] == 2;
    if method == "TX_BOUNDARY"
        && (!v2 || scenario != "short-ethernet" || report["verification_layer"] != "tx_boundary")
    {
        bail!("MPLS TX_BOUNDARY requires schema 2, short-ethernet and explicit boundary layer");
    }
    let limited = checks
        .iter()
        .filter(|v| v2 && v["classification"] == "environment_limited")
        .count();
    if v2 {
        if report["verification_layer"]
            != if method == "TX_BOUNDARY" {
                "tx_boundary"
            } else {
                "ethernet_receive"
            }
        {
            bail!("MPLS verification layer mismatch");
        }
        for (index, check) in checks.iter().enumerate() {
            let classification = check["classification"]
                .as_str()
                .context("MPLS check classification missing")?;
            if !["passed", "failed", "environment_limited"].contains(&classification)
                || (check["passed"] == true) != (classification == "passed")
            {
                bail!("MPLS contradictory check classification");
            }
            if classification == "environment_limited"
                && (method == "TX_BOUNDARY"
                    || scenario != "short-ethernet"
                    || check["environment_unavailable"] != true)
            {
                bail!("MPLS unqualified environment limitation");
            }
            if method == "TX_BOUNDARY" && check["passed"] == true {
                let expected_method =
                    ["ECHO", "ECHO", "TC_TTL", "TC_TTL", "PADDING", "PADDING"][index];
                if check["request"]["method"] != expected_method
                    || check["request"]["round"] != (index % 2 + 1)
                {
                    bail!("MPLS boundary selected case/round mismatch");
                }
                validate_boundary_check(check)?;
            }
        }
        let passed = checks.iter().filter(|v| v["passed"] == true).count();
        let outcome = if report.get("error").is_some()
            || checks.is_empty()
            || checks.len() - passed - limited > 0
        {
            "failed"
        } else if limited > 0 {
            "environment_limited"
        } else {
            "passed"
        };
        if report["outcome"] != outcome
            || report["summary"]["environment_limited"] != limited
            || (report["passed"] == true) != (outcome == "passed")
        {
            bail!("MPLS report outcome or environment count mismatch");
        }
    }
    let passed = checks.iter().filter(|v| v["passed"] == true).count();
    if report["summary"]["total"] != checks.len()
        || report["summary"]["passed"] != passed
        || report["summary"]["failed"] != checks.len() - passed - limited
        || (report["passed"] == true && (checks.len() != expected || passed != expected))
    {
        bail!("MPLS client report count or empty success mismatch");
    }
    Ok(())
}

fn validate_boundary_check(check: &Value) -> Result<()> {
    let response = &check["response"];
    let b = &response["boundary_evidence"];
    let controls = response["controls"]
        .as_array()
        .context("MPLS boundary controls missing")?;
    let events = response["source_events"]
        .as_array()
        .context("MPLS boundary source events missing")?;
    if b["errno"] != 22
        || b["submitted"] != false
        || b["wire_receive_verified"] != false
        || b["source_identity_unchanged"] != true
        || b["actual_peer_responses"] != 0
        || b["expected_frame"]["wire_length"] != 13
        || response["quiet_ms"] != 500
        || !response["peer"].is_null()
        || controls.len() != 2
        || controls
            .iter()
            .any(|c| c["passed"] != true || c["request"]["method"] != "INVALID_REQUEST")
    {
        bail!("MPLS boundary rejection/control proof incomplete");
    }
    let expected_sha = check["request"]["frame"]["sha256"]
        .as_str()
        .context("MPLS boundary request hash missing")?;
    if expected_sha.len() != 64 || !expected_sha.bytes().all(|c| c.is_ascii_hexdigit()) {
        bail!("MPLS boundary request hash invalid");
    }
    let preview = b["expected_frame"]["preview_hex"]
        .as_str()
        .context("MPLS boundary preview missing")?;
    let decoded = &check["request"]["decoded"];
    let expected_preview = format!(
        "{}{}08",
        decoded["ethernet_source"]
            .as_str()
            .context("MPLS boundary source MAC missing")?
            .replace(':', ""),
        decoded["ethernet_destination"]
            .as_str()
            .context("MPLS boundary destination MAC missing")?
            .replace(':', "")
    );
    if preview.len() != 26
        || preview != expected_preview
        || !preview.bytes().all(|c| c.is_ascii_hexdigit())
        || b["expected_frame"]["truncated"] != false
    {
        bail!("MPLS boundary independent 13-byte oracle mismatch");
    }
    let wire = (0..13)
        .map(|i| u8::from_str_radix(&preview[i * 2..i * 2 + 2], 16))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if b["expected_frame"]["sha256"] != format!("{:x}", Sha256::digest(&wire)) {
        bail!("MPLS boundary frame hash mismatch");
    }
    let accepted = events
        .iter()
        .find(|e| e["kind"] == "accepted")
        .context("MPLS boundary accepted event missing")?;
    let output = events
        .iter()
        .find(|e| e["kind"] == "tx_error")
        .context("MPLS boundary TX error missing")?;
    if events.len() != 2
        || accepted["request_sha256"] != check["request"]["frame"]["sha256"]
        || output["request_sha256"] != accepted["request_sha256"]
        || output["request_id"] != accepted["request_id"]
        || output["event_id"].as_u64() <= accepted["event_id"].as_u64()
        || output["frame"] != b["expected_frame"]
        || output["errno"] != 22
        || output["submitted"] != false
        || output["scenario"] != "short-ethernet"
    {
        bail!("MPLS boundary current-request event proof mismatch");
    }
    for (key, delta) in [
        ("accepted", 1),
        ("tx_error", 1),
        ("tx_submitted", 0),
        ("suppressed", 0),
    ] {
        let before = b["counters_before"][key]
            .as_u64()
            .context("MPLS boundary before counter missing")?;
        let after = b["counters_after"][key]
            .as_u64()
            .context("MPLS boundary after counter missing")?;
        if before.checked_add(delta) != Some(after) {
            bail!("MPLS boundary counter delta mismatch");
        }
    }
    Ok(())
}

impl ManagedVerification for MplsVerification {
    type Config = MplsConfig;
    const LIMITS: (u64, u64) = (REPORT_LIMIT, EXECUTION_BUDGET_SECS);
    const STDERR_LIMIT: usize = STDERR_LIMIT;
    const STRICT_STDERR: bool = true;
    const CLEANUP_TIMEOUT_SECS: u64 = CLEANUP_BUDGET_SECS;

    fn validate(config: &Self::Config, request: &Value) -> Result<()> {
        let parsed = MethodPathRequest::parse(request)?;
        if parsed.path != PATH {
            return Err(Failure::invalid_input("config.test: choose echo path"));
        }
        config.test_budget(&parsed.method)?;
        Ok(())
    }

    fn preflight<'a>(
        config: &'a Self::Config,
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
                    "config.test: MPLS source and peer require matching mpls schema image labels; save configuration and restart explicitly",
                ));
            }
            if resource["Image"] != image_id {
                return Err(Failure::conflict(
                    "config.test: MPLS client image differs from actual source; restart explicitly",
                ));
            }
            let instance_id = resource["Config"]["Labels"][docker::INSTANCE]
                .as_str()
                .context("missing instance")?;
            let source_id = docker::container_id(resource)?;
            link::snapshot(deployment, instance_id, &source_id, config).await?;
            link::client_preflight(deployment, instance_id, &source_id, config, &parsed.method)
                .await?;
            Ok(())
        })
    }

    fn prepare<'a>(
        config: &'a Self::Config,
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
                bail!("MPLS source identity changed before peer creation");
            }
            let state = link::snapshot(
                deployment,
                &run.instance_id,
                &run.source_container_id,
                config,
            )
            .await?;
            let (view, interface) = link::client_preflight(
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
                .context("MPLS runtime ID missing")?;
            let boot_id = state["boot_id"].as_str().context("MPLS boot ID missing")?;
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
            ]);
            if config.link.is_bridge() {
                args.extend(["--mac-address".into(), config.client_mac.clone()]);
            }
            args.extend([
                "--entrypoint".into(),
                "python3".into(),
                image.into(),
                "-u".into(),
                "/opt/protocol-target-lab/client.py".into(),
            ]);
            args.extend(config_args(config)?);
            args.extend([
                "--interface".into(),
                interface,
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
        config: &'a Self::Config,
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
            report["scope"] = if method == "TX_BOUNDARY" {
                "same-host actual AF_PACKET kernel rejection and processing controls; no 13-byte Ethernet receive proof"
            } else {
                "same-host disposable software L2 peer; physical and native kernel oracle are separately verified"
            }
            .into();
            if let Err(err) = validate_report(report, &method, config.scenario.mode()) {
                report["passed"] = false.into();
                report["error"] = json!(format!("{err:#}"));
                report["outcome"] = "failed".into();
            }
            let observed = link::snapshot(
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
                    [
                        "boot_id",
                        "runtime_id",
                        "config_sha256",
                        "interface",
                        "filter",
                    ]
                    .iter()
                    .all(|k| after[k] == before_state[k])
                });
            if !unchanged {
                report["passed"] = false.into();
                if report["error"].is_null() {
                    report["error"] =
                        "MPLS source identity or packet link changed during testing".into();
                }
                report["source_verification_error"] =
                    json!(observed.err().map(|e| format!("{e:#}")).unwrap_or_else(|| {
                        "MPLS source identity or packet link changed during testing".into()
                    }));
            }
            if report["passed"] != true && report["error"].is_string() {
                report["outcome"] = "failed".into();
            }
        })
    }

    fn confirm_with_settings<'a>(
        self,
        config: &'a Self::Config,
        _settings: &'a Settings,
        run: &'a TestRun,
        deployment: &'a str,
        target: &'a [Value],
        report: &'a mut Value,
    ) -> BoxFuture<'a, ()> {
        self.confirm(config, run, deployment, target, report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;

    #[test]
    fn mpls_verification_validates_cases_and_echo_path() {
        let base = ProtocolConfig::from(MplsConfig::default());
        for method in ["ECHO", "TC_TTL", "PADDING", "INVALID_REQUEST", "ALL"] {
            assert!(
                crate::protocols::verification::validate_request(
                    &base,
                    &json!({"method": method, "path": PATH})
                )
                .is_ok(),
                "{method}"
            );
        }
        assert!(
            crate::protocols::verification::validate_request(
                &base,
                &json!({"method": "TX_BOUNDARY", "path": PATH})
            )
            .is_err()
        );
        let short_eth = ProtocolConfig::from(
            MplsConfig::default()
                .patch(json!({"scenario": {"mode": "short-ethernet"}}))
                .unwrap(),
        );
        assert!(
            crate::protocols::verification::validate_request(
                &short_eth,
                &json!({"method": "TX_BOUNDARY", "path": PATH})
            )
            .is_ok()
        );
        for bad in [
            json!({"method": "ALL", "path": "membership"}),
            json!({"method": "UNKNOWN", "path": PATH}),
            json!({"method": "ALL", "path": PATH, "extra": 1}),
        ] {
            assert!(
                crate::protocols::verification::validate_request(&base, &bad).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn boundary_proof_requires_actual_error_controls_and_counter_deltas() {
        let frame = json!({
            "wire_length": 13,
            "sha256": "fbc62a64c884cf00c9b550ea09bd1b9e5e40854453f70fb52007c549babc411b",
            "preview_hex": "02000000581002000000582008",
            "truncated": false
        });
        let sha = "a".repeat(64);
        let check = json!({
            "passed": true,
            "request": {
                "frame": {"sha256": sha},
                "decoded": {
                    "ethernet_source": "02:00:00:00:58:10",
                    "ethernet_destination": "02:00:00:00:58:20"
                }
            },
            "response": {
                "quiet_ms": 500,
                "peer": null,
                "controls": [
                    {"passed": true, "request": {"method": "INVALID_REQUEST"}},
                    {"passed": true, "request": {"method": "INVALID_REQUEST"}}
                ],
                "source_events": [
                    {"kind": "accepted", "request_sha256": sha, "request_id": 1, "event_id": 1},
                    {
                        "kind": "tx_error",
                        "request_sha256": sha,
                        "request_id": 1,
                        "event_id": 2,
                        "frame": frame,
                        "errno": 22,
                        "submitted": false,
                        "scenario": "short-ethernet"
                    }
                ],
                "boundary_evidence": {
                    "expected_frame": frame,
                    "errno": 22,
                    "submitted": false,
                    "wire_receive_verified": false,
                    "source_identity_unchanged": true,
                    "actual_peer_responses": 0,
                    "counters_before": {"accepted": 1, "tx_error": 1, "tx_submitted": 0, "suppressed": 0},
                    "counters_after": {"accepted": 2, "tx_error": 2, "tx_submitted": 0, "suppressed": 0}
                }
            }
        });
        assert!(validate_boundary_check(&check).is_ok());
        for (path, value) in [
            ("/response/boundary_evidence/errno", json!(1)),
            ("/response/boundary_evidence/submitted", json!(true)),
            (
                "/response/boundary_evidence/wire_receive_verified",
                json!(true),
            ),
            (
                "/response/boundary_evidence/counters_after/tx_submitted",
                json!(1),
            ),
            ("/response/source_events/1/request_id", json!(2)),
            ("/response/source_events/1/event_id", json!(0)),
            ("/response/controls/1/passed", json!(false)),
            ("/response/controls", json!([])),
        ] {
            let mut invalid = check.clone();
            *invalid.pointer_mut(path).unwrap() = value;
            assert!(validate_boundary_check(&invalid).is_err(), "{path}");
        }
    }

    #[test]
    fn environment_counts_never_become_receive_success_or_boundary_success() {
        let checks = (0..8)
            .map(|i| {
                json!({
                    "passed": i >= 6,
                    "classification": if i >= 6 { "passed" } else { "environment_limited" },
                    "environment_unavailable": i < 6
                })
            })
            .collect::<Vec<_>>();
        let mut r = json!({
            "verification_schema": 2,
            "verification_layer": "ethernet_receive",
            "outcome": "environment_limited",
            "protocol": "mpls",
            "passed": false,
            "checks": checks,
            "summary": {
                "actual_requests": 8,
                "actual_responses": 0,
                "total": 8,
                "passed": 2,
                "failed": 0,
                "environment_limited": 6
            }
        });
        assert!(validate_report(&r, "ALL", "short-ethernet").is_ok());
        assert!(validate_report(&r, "ALL", "normal").is_err());
        assert!(validate_report(&r, "TX_BOUNDARY", "short-ethernet").is_err());
        r["passed"] = true.into();
        assert!(validate_report(&r, "ALL", "short-ethernet").is_err());
    }

    #[test]
    fn empty_or_inconsistent_reports_cannot_pass() {
        let mut r = json!({
            "protocol": "mpls",
            "passed": true,
            "checks": [],
            "summary": {"actual_requests": 0, "actual_responses": 0, "total": 0, "passed": 0, "failed": 0}
        });
        assert!(validate_report(&r, "ALL", "normal").is_err());
        r["passed"] = false.into();
        assert!(validate_report(&r, "ALL", "normal").is_ok());
        r["checks"] = json!([{"passed": true}, {"passed": true}]);
        r["summary"] = json!({"actual_requests": 2, "actual_responses": 2, "total": 2, "passed": 2, "failed": 0});
        r["passed"] = true.into();
        assert!(validate_report(&r, "ECHO", "normal").is_ok());
        assert!(validate_report(&r, "ALL", "normal").is_err());
        r["summary"]["actual_requests"] = json!(0);
        assert!(validate_report(&r, "ECHO", "normal").is_err());
        r["summary"]["actual_requests"] = json!(2);
        r["summary"]["actual_responses"] = json!(0);
        assert!(validate_report(&r, "ECHO", "normal").is_err());
        r["summary"]["actual_responses"] = json!(2);
        r["passed"] = json!(false);
        r["summary"]["actual_responses"] = json!(3);
        assert!(validate_report(&r, "ECHO", "normal").is_ok());
        r["passed"] = json!(true);
        r["summary"]["total"] = json!(99);
        assert!(validate_report(&r, "ECHO", "normal").is_err());
    }
}
