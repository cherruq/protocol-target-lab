use super::{
    config::{ProfinetConfig, RUNTIME_LABEL, config_args},
    link,
};
use crate::{shared::managed::StartPlan, storage::Settings};
use anyhow::Result;

pub fn service_args(
    config: &ProfinetConfig,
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
        "NET_RAW".into(),
        "--cap-add".into(),
        "NET_ADMIN".into(),
        "--ipc".into(),
        "private".into(),
        "--label".into(),
        format!("{RUNTIME_LABEL}={nonce}"),
        "--env".into(),
        format!("PLAB_RUNTIME_ID={nonce}"),
        immutable_image,
    ]);
    args.extend(config_args(config)?);
    Ok(())
}

pub async fn prepare_start(
    config: &ProfinetConfig,
    settings: &Settings,
    deployment: &str,
    instance: &str,
) -> Result<StartPlan> {
    let res = link::prepare_for_start(settings, deployment, instance, config).await?;
    Ok(StartPlan {
        network: format!("name={}", res.management_id),
        extra_docker_args: vec![
            "--network".into(),
            format!("name={},mac-address={}", res.data_id, config.dcp.mac),
            "--mount".into(),
            format!(
                "type=volume,source={},target={}",
                res.volume_name,
                link::STORE_PATH
            ),
            "--env".into(),
            format!("PLAB_DEPLOYMENT_ID={deployment}"),
            "--env".into(),
            format!("PLAB_INSTANCE_ID={instance}"),
            "--env".into(),
            format!("PLAB_STORE_NONCE={}", res.store_nonce),
        ],
        extra_worker_args: vec![],
    })
}

pub async fn probe(
    config: &ProfinetConfig,
    settings: &Settings,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    link::snapshot(settings, deployment, instance, source_id, config).await?;
    Ok(())
}

pub async fn preflight(
    config: &ProfinetConfig,
    settings: &Settings,
    deployment: &str,
    instance: &str,
    own: Option<&ProfinetConfig>,
    own_id: Option<&str>,
) -> Result<()> {
    link::preflight(settings, deployment, instance, config, own, own_id).await
}

pub async fn on_start_failure(settings: &Settings, deployment: &str, instance: &str) -> Result<()> {
    link::cleanup_empty(settings, deployment, instance, false).await
}

pub async fn cleanup_after_stop(
    settings: &Settings,
    deployment: &str,
    instance: &str,
) -> Result<()> {
    link::cleanup_empty(settings, deployment, instance, true).await
}

pub async fn reconcile_running(
    config: &ProfinetConfig,
    settings: &Settings,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    link::snapshot(settings, deployment, instance, source_id, config).await?;
    Ok(())
}
