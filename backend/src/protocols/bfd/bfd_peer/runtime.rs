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

pub async fn probe(
    config: &BfdConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    super::config::snapshot(deployment, instance, source_id, config).await?;
    Ok(())
}
