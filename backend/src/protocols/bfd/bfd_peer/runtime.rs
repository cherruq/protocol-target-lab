use super::config::BfdConfig;
use anyhow::Result;
pub fn service_args(
    config: &BfdConfig,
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
        format!("{}={nonce}", super::config::RUNTIME_LABEL),
        "--env".into(),
        format!("PLAB_RUNTIME_ID={nonce}"),
        immutable_image,
        "--config-json".into(),
        serde_json::to_string(config)?,
    ]);
    Ok(())
}

use crate::model::ProtocolConfig;

pub async fn check_candidate(
    config: &BfdConfig,
    own: Option<&ProtocolConfig>,
    own_id: Option<&str>,
) -> Result<()> {
    let previous = match own {
        Some(ProtocolConfig::Bfd(value)) => Some(value),
        _ => None,
    };
    super::config::preflight(config, previous, own_id).await
}

pub async fn probe(
    config: &BfdConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    super::config::snapshot(deployment, instance, source_id, config).await?;
    Ok(())
}
