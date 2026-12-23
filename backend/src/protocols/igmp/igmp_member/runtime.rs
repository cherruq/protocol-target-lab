use super::{
    config::{IgmpConfig, RUNTIME_LABEL, config_args},
    link,
};
use crate::{shared::managed::StartPlan, storage::Settings};
use anyhow::Result;

pub fn service_args(
    config: &IgmpConfig,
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
        immutable_image,
    ]);
    args.extend(config_args(config)?);
    Ok(())
}

pub async fn prepare_start(
    config: &IgmpConfig,
    settings: &Settings,
    deployment: &str,
    instance: &str,
    previous: Option<&IgmpConfig>,
) -> Result<StartPlan> {
    if let Some(old) = previous.filter(|old| old.link != config.link) {
        link::stop_link(settings, deployment, instance, old).await?;
    }
    let ctx = link::prepare_start(settings, deployment, instance, config).await?;
    let network = if config.link.is_bridge() {
        format!(
            "name={},driver-opt=com.docker.network.endpoint.sysctls=net.ipv4.conf.IFNAME.force_igmp_version=2",
            ctx.network_mode
        )
    } else {
        ctx.network_mode
    };
    let extra_worker_args = if let Some(ip) = ctx.interface_ip {
        vec![
            "--interface".into(),
            ctx.interface,
            "--interface-ip".into(),
            ip,
        ]
    } else {
        vec![]
    };
    Ok(StartPlan {
        network,
        extra_docker_args: vec![],
        extra_worker_args,
    })
}

pub async fn probe(
    config: &IgmpConfig,
    settings: &Settings,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    link::snapshot(settings, deployment, instance, source_id, config).await?;
    Ok(())
}

pub async fn preflight(
    config: &IgmpConfig,
    settings: &Settings,
    deployment: &str,
    instance: &str,
    own: Option<&IgmpConfig>,
    own_id: Option<&str>,
) -> Result<()> {
    link::preflight(settings, deployment, instance, config, own, own_id).await
}

pub async fn after_start_ready(deployment: &str, instance: &str) -> Result<()> {
    link::cleanup_empty(deployment, instance, false).await
}

pub async fn on_start_failure(
    config: &IgmpConfig,
    settings: &Settings,
    deployment: &str,
    instance: &str,
) -> Result<()> {
    link::stop_link(settings, deployment, instance, config).await?;
    link::cleanup_empty(deployment, instance, false).await
}

pub async fn cleanup_after_stop(
    config: &IgmpConfig,
    settings: &Settings,
    deployment: &str,
    instance: &str,
) -> Result<()> {
    link::stop_link(settings, deployment, instance, config).await?;
    link::cleanup_deployment_vxlan(settings, deployment).await?;
    link::cleanup_empty(deployment, instance, true).await
}

pub async fn reconcile_running(
    config: &IgmpConfig,
    settings: &Settings,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    link::snapshot(settings, deployment, instance, source_id, config).await?;
    Ok(())
}
