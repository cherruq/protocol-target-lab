//! Disposable same-image RFC 2131 DHCPv4 verification peer.
use super::{
    config::{
        CASES, CLEANUP_BUDGET_SECS, DhcpConfig, EXECUTION_BUDGET_SECS, OBSERVER_PORT, PATH,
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
use serde_json::Value;

const REPORT_LIMIT: u64 = 262_144;
const STDERR_LIMIT: usize = 65_536;

pub struct DhcpVerification {
    method: String,
    before_id: Value,
    before_image: Value,
    pid: Value,
    start: Value,
    before_state: Value,
}

fn validate_report(report: &Value, method: &str) -> Result<()> {
    let checks = report["checks"]
        .as_array()
        .context("DHCP report checks missing")?;
    let expected_checks = if method == "ALL" { 3 } else { 1 };
    if !report["passed"].is_boolean()
        || report["protocol"] != "dhcp"
        || checks.len() > expected_checks
        || checks.iter().any(|v| !v["passed"].is_boolean())
    {
        bail!("invalid DHCP report contract");
    }
    let summary = &report["summary"];
    for k in ["total", "passed", "failed", "tx_packets", "rx_packets"] {
        if !summary[k].is_u64() {
            bail!("DHCP report summary count missing: {k}");
        }
    }
    let pass = checks.iter().filter(|v| v["passed"] == true).count();
    if summary["total"] != checks.len()
        || summary["passed"] != pass
        || summary["failed"] != checks.len() - pass
    {
        bail!("DHCP report check counts inconsistent");
    }
    if report["passed"] == true && (checks.len() != expected_checks || pass != checks.len()) {
        bail!("DHCP empty or partial checks cannot pass");
    }
    Ok(())
}

impl ManagedVerification for DhcpVerification {
    type Config = DhcpConfig;
    const LIMITS: (u64, u64) = (REPORT_LIMIT, EXECUTION_BUDGET_SECS);
    const STDERR_LIMIT: usize = STDERR_LIMIT;
    const STRICT_STDERR: bool = true;
    const CLEANUP_TIMEOUT_SECS: u64 = CLEANUP_BUDGET_SECS;

    fn validate(config: &Self::Config, request: &Value) -> Result<()> {
        config.validate()?;
        let parsed = MethodPathRequest::parse(request)?;
        if parsed.path != PATH {
            return Err(Failure::invalid_input("config.test: choose dhcp path"));
        }
        if !CASES.contains(&parsed.method.as_str()) {
            return Err(Failure::invalid_input(
                "config.test: select DHCP verification case or ALL",
            ));
        }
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
        Box::pin(async { bail!("DHCP verification preflight requires manager settings") })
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
            Self::validate(config, request)?;
            if !image_schemas_match(&metadata["Config"]["Labels"])
                || !image_schemas_match(&resource["Config"]["Labels"])
            {
                return Err(Failure::conflict(
                    "config.test: DHCP source and peer require matching dhcp schema and dnsmasq version labels; restart explicitly",
                ));
            }
            if resource["Image"] != image_id {
                return Err(Failure::conflict(
                    "config.test: DHCP client image differs from actual source; restart explicitly",
                ));
            }
            let instance_id = resource["Config"]["Labels"][docker::INSTANCE]
                .as_str()
                .context("missing instance")?;
            let source_id = docker::container_id(resource)?;
            link::snapshot(settings, deployment, instance_id, &source_id, config).await?;
            link::client_preflight(settings, deployment, instance_id, &source_id, config).await?;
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
        Box::pin(async { bail!("DHCP verification prepare requires manager settings") })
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
                bail!("DHCP source identity changed before peer creation");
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
            )
            .await?;
            let runtime_id = state["runtime_id"]
                .as_str()
                .context("DHCP runtime ID missing")?;
            let boot_id = state["boot_id"].as_str().context("DHCP boot ID missing")?;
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
            report["error"] = "DHCP confirmation requires manager settings".into();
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
            report["scope"] =
                "isolated dual-bridge owned-data-l2 RFC 2131 DHCPv4 verification against real dnsmasq 2.90".into();
            if let Err(err) = validate_report(report, &method) {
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
                        "DHCP source identity or packet link changed during testing".into();
                }
                report["source_verification_error"] = observed
                    .err()
                    .map(|e| format!("{e:#}"))
                    .unwrap_or_else(|| {
                        "DHCP source identity or packet link changed during testing".into()
                    })
                    .into();
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn report_contract_rejects_empty_or_partial_pass() {
        let mut r = json!({
            "protocol": "dhcp",
            "passed": true,
            "checks": [],
            "summary": {
                "total": 0,
                "passed": 0,
                "failed": 0,
                "tx_packets": 0,
                "rx_packets": 0
            }
        });
        assert!(validate_report(&r, "ALL").is_err());
        r["passed"] = false.into();
        assert!(validate_report(&r, "ALL").is_ok());

        r["checks"] = json!([
            {"name": "DORA_LEASE", "passed": true},
            {"name": "RENEW_NAK", "passed": true},
            {"name": "MALFORMED_RESILIENCE", "passed": true}
        ]);
        r["summary"] = json!({
            "total": 3,
            "passed": 3,
            "failed": 0,
            "tx_packets": 6,
            "rx_packets": 4
        });
        r["passed"] = true.into();
        assert!(validate_report(&r, "ALL").is_ok());
        assert!(validate_report(&r, "DORA_LEASE").is_err());
    }
}
