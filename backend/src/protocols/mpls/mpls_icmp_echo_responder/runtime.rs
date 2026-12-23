use super::{
    config::{MplsConfig, RUNTIME_LABEL, config_args},
    link,
};
use crate::shared::managed::StartPlan;
use anyhow::Result;

pub fn service_args(
    config: &MplsConfig,
    immutable_image: String,
    args: &mut Vec<String>,
) -> Result<()> {
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    args.extend([
        "--user".into(),
        "0:0".into(),
        "--cap-drop".into(),
        "ALL".into(),
        "--cap-add".into(),
        "NET_RAW".into(),
        "--ipc".into(),
        "private".into(),
        "--label".into(),
        format!("{RUNTIME_LABEL}={nonce}"),
        "--env".into(),
        format!("PLAB_RUNTIME_ID={nonce}"),
    ]);
    if config.link.is_bridge() {
        args.extend(["--mac-address".into(), config.source_mac.clone()]);
    }
    args.push(immutable_image);
    args.extend(config_args(config)?);
    Ok(())
}

pub async fn prepare_start(
    config: &MplsConfig,
    deployment: &str,
    instance: &str,
) -> Result<StartPlan> {
    config.validate()?;
    let network = link::network_for_start(deployment, instance, config).await?;
    Ok(StartPlan {
        network,
        extra_docker_args: vec![],
        extra_worker_args: vec![],
    })
}

pub async fn probe(
    config: &MplsConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    link::snapshot(deployment, instance, source_id, config).await?;
    Ok(())
}

pub async fn preflight(
    config: &MplsConfig,
    deployment: &str,
    instance: &str,
    own: Option<&MplsConfig>,
    own_id: Option<&str>,
) -> Result<()> {
    link::preflight(deployment, instance, config, own, own_id).await
}

pub async fn after_start_ready(deployment: &str, instance: &str) -> Result<()> {
    link::cleanup_empty(deployment, instance, false).await
}

pub async fn on_start_failure(deployment: &str, instance: &str) -> Result<()> {
    link::cleanup_empty(deployment, instance, false).await
}

pub async fn cleanup_after_stop(deployment: &str, instance: &str) -> Result<()> {
    link::cleanup_empty(deployment, instance, true).await
}

pub async fn reconcile_running(
    config: &MplsConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    link::snapshot(deployment, instance, source_id, config).await?;
    Ok(())
}
