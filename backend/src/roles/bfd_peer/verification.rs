use super::config::BfdConfig;
use crate::{
    docker,
    testing::{TestRequest, TestRun},
};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
pub const LIMITS: (u64, u64) = (512 * 1024, 135);

pub fn validate(config: &BfdConfig, request: &TestRequest) -> Result<()> {
    if !config.cases().contains(&request.method.as_str()) || request.path != super::config::PATH {
        bail!("config.test: choose the current applied BFD scenario or ALL and session path");
    }
    config.test_budget()?;
    Ok(())
}
pub async fn preflight(
    config: &BfdConfig,
    resource: &Value,
    image_id: &str,
    deployment: &str,
) -> Result<()> {
    let instance_id = resource["Config"]["Labels"][docker::INSTANCE]
        .as_str()
        .context("missing instance")?;
    let source_id = docker::container_id(resource)?;
    if resource["Image"] != image_id {
        bail!(
            "config.test: BFD client image differs from running source image; restart explicitly to apply the configured image"
        );
    }
    let state = super::config::snapshot(deployment, instance_id, &source_id, config).await?;
    super::config::client_preflight(config, &state).await?;
    Ok(())
}
pub struct Identity {
    pid: Value,
    start: Value,
    boot: Value,
    nonce: Value,
}
pub async fn prepare(
    config: &BfdConfig,
    run: &TestRun,
    deployment: &str,
    image: &str,
    args: &mut Vec<String>,
) -> Result<Identity> {
    let before = docker::owned(deployment, Some(&run.instance_id)).await?;
    if before.len() != 1 || before[0]["Image"] != image {
        bail!("BFD source image changed before client execution");
    }
    let state = super::config::snapshot(
        deployment,
        &run.instance_id,
        &run.source_container_id,
        config,
    )
    .await?;
    let interface = super::config::client_preflight(config, &state).await?;
    args.extend([
        "--user".into(),
        "0:0".into(),
        "--cap-drop".into(),
        "ALL".into(),
        "--cap-add".into(),
        "NET_RAW".into(),
        "--ipc".into(),
        "private".into(),
    ]);
    crate::shared::verification_client::append_args(
        args,
        image,
        &run.request,
        &config.bind_ip,
        super::config::PORT,
    );
    args.extend([
        "--config-json".into(),
        serde_json::to_string(&run.applied_config)?,
        "--interface".into(),
        interface,
        "--observer-host".into(),
        "127.0.0.1".into(),
        "--observer-port".into(),
        super::config::OBSERVER_PORT.to_string(),
        "--expected-boot-id".into(),
        state["boot_id"]
            .as_str()
            .context("BFD boot missing")?
            .into(),
        "--expected-runtime-id".into(),
        state["runtime_id"]
            .as_str()
            .context("BFD runtime missing")?
            .into(),
    ]);
    Ok(Identity {
        pid: before[0]["State"]["Pid"].clone(),
        start: before[0]["State"]["StartedAt"].clone(),
        boot: state["boot_id"].clone(),
        nonce: state["runtime_id"].clone(),
    })
}
pub async fn confirm(
    config: &BfdConfig,
    run: &TestRun,
    deployment: &str,
    target: &[Value],
    identity: Identity,
    report: &mut Value,
) {
    let Identity {
        pid,
        start,
        boot,
        nonce,
    } = identity;
    let result = super::config::snapshot(
        deployment,
        &run.instance_id,
        &run.source_container_id,
        config,
    )
    .await;
    let unchanged = target.len() == 1
        && target[0]["State"]["Pid"] == pid
        && target[0]["State"]["StartedAt"] == start
        && result
            .as_ref()
            .is_ok_and(|state| state["boot_id"] == boot && state["runtime_id"] == nonce);
    if !unchanged {
        report["passed"] = false.into();
        report["source_verification_error"] = json!(
            result
                .err()
                .map(|error| format!("{error:#}"))
                .unwrap_or_else(|| "BFD source PID/boot changed during testing".into())
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;
    #[test]
    fn bfd_verification_requires_the_applied_scenario_and_session_path() {
        let config = ProtocolConfig::from(BfdConfig::default());
        assert!(
            TestRequest {
                method: "NORMAL".into(),
                path: super::super::config::PATH.into()
            }
            .validate_for(&config)
            .is_ok()
        );
        for request in [
            TestRequest {
                method: "POLL".into(),
                path: super::super::config::PATH.into(),
            },
            TestRequest {
                method: "ALL".into(),
                path: "/ok".into(),
            },
        ] {
            assert!(request.validate_for(&config).is_err());
        }
    }
}
