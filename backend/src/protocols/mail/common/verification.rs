use super::{
    config::{MailConfig, MailSpec, require_no_secret_leak},
    runtime,
};
use crate::{framework::Failure, shared::verification_client::MethodPathRequest, testing::TestRun};
use anyhow::Result;
use serde_json::{Value, json};

pub const LIMITS: (u64, u64) = (512 * 1024, 45);

pub fn validate(spec: &MailSpec, config: &MailConfig, request: &Value) -> Result<()> {
    let parsed = MethodPathRequest::parse(request)?;
    if !config.cases(spec).contains(&parsed.method.as_str()) || parsed.path != spec.path {
        return Err(Failure::invalid_input(format!(
            "config.test: choose an available {} verification case on path '{}' matching applied tls_enabled and allow_mailbox_write settings",
            spec.rfc_label, spec.path
        )));
    }
    Ok(())
}

pub fn preflight(metadata: &Value, resource: &Value) -> Result<()> {
    if !runtime::has_required_labels(metadata) || !runtime::has_required_labels(resource) {
        return Err(Failure::conflict(
            "config.test: mail source and verification client require matching mail/dovecot/tls schema image labels; save configuration and restart explicitly",
        ));
    }
    Ok(())
}

pub fn prepare(
    spec: &MailSpec,
    config: &MailConfig,
    run: &TestRun,
    image: &str,
    args: &mut Vec<String>,
) -> Result<()> {
    let parsed = MethodPathRequest::parse(&run.request)?;
    args.extend([
        "--cap-drop".into(),
        "ALL".into(),
        "--ipc".into(),
        "private".into(),
        "--read-only".into(),
        "--user".into(),
        "65532:65532".into(),
        "--entrypoint".into(),
        "python3".into(),
        image.into(),
        "-u".into(),
        "/opt/protocol-target-lab/mail_verify.py".into(),
        "--profile".into(),
        spec.profile.into(),
        "--method".into(),
        parsed.method,
        "--path".into(),
        parsed.path,
        "--host".into(),
        config.probe_ip().into(),
        "--port".into(),
        config.port.to_string(),
        "--config-json".into(),
        serde_json::to_string(&run.applied_config)?,
    ]);
    Ok(())
}

pub fn confirm(config: &MailConfig, report: &mut Value) {
    if let Err(err) = require_no_secret_leak(config, report) {
        report["passed"] = json!(false);
        report["error"] = json!(err.to_string());
    }
}
