use super::ArpClientConfig;
use crate::{docker, l2, model::ProtocolConfig, storage::Settings};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

pub const TASK_LABEL: &str = "io.protocol-target-lab.arp-client-task";
const CAPABILITY: &str = "io.protocol-target-lab.arp-client-finite-schema";
const WHOIS_DISCOVERY: &str = "io.protocol-target-lab.arp-client-whois-discovery-schema";
const CONTROL: &str = "/opt/protocol-target-lab/server.py";

pub fn task_instance(deployment: &str) -> String {
    format!("arp-task-{deployment}")
}

pub async fn cleanup(deployment: &str) -> Result<()> {
    let instance = task_instance(deployment);
    let resources = docker::owned(deployment, Some(&instance)).await?;
    if resources.len() > 1 {
        bail!("multiple ARP task sources found; cleanup requires unique ownership");
    }
    if let Some(resource) = resources.first() {
        if resource["Config"]["Labels"][TASK_LABEL] != "1" {
            bail!("ARP task container ownership is ambiguous");
        }
        docker::remove(resource, deployment, &instance).await?;
    }
    l2::cleanup_empty(deployment, &instance, true).await
}

pub struct Source {
    pub container_id: String,
    pub image: String,
    pub runtime: String,
    started_at: Value,
    pid: Value,
}

impl Source {
    pub async fn start(
        settings: &Settings,
        deployment: &str,
        config: &ArpClientConfig,
        count: Option<u16>,
    ) -> Result<Self> {
        let instance = task_instance(deployment);
        let protocol = ProtocolConfig::ArpClient(config.clone());
        let image = docker::prepare_image(settings.image_for("arp-client"), &protocol).await?;
        if count.is_none() {
            config.peer_mac()?;
        } else {
            let rows: Vec<Value> =
                serde_json::from_str(&docker::cmd(&["image", "inspect", &image]).await?)?;
            let row = rows
                .first()
                .context("ARP image inspect returned no metadata")?;
            let labels = &row["Config"]["Labels"];
            if labels[CAPABILITY] != "1" {
                bail!("ARP image does not support finite requests; import matching assets");
            }
            if config.server_mac.is_none() && labels[WHOIS_DISCOVERY] != "1" {
                bail!(
                    "ARP image does not support WHOIS without a peer MAC; import matching assets"
                );
            }
        }
        l2::preflight(deployment, &instance, config, None, None).await?;
        let container_id =
            docker::start_arp_task(deployment, &instance, config, &image, count).await?;
        let mut failure = None;
        for _ in 0..12 {
            match l2::snapshot(deployment, &instance, &container_id, config).await {
                Ok(snapshot) => {
                    let row = inspect(&container_id).await?;
                    let runtime = l2::runtime_id(&row)?;
                    if row["Config"]["Labels"][TASK_LABEL] != "1"
                        || row["Image"] != image
                        || row["State"]["Running"] != true
                        || snapshot["runtime_id"] != runtime
                    {
                        bail!("ARP task changed during readiness verification");
                    }
                    return Ok(Self {
                        container_id,
                        image,
                        runtime,
                        started_at: row["State"]["StartedAt"].clone(),
                        pid: row["State"]["Pid"].clone(),
                    });
                }
                Err(error) => failure = Some(error),
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Err(failure.expect("at least one readiness check"))
    }

    pub async fn round(&self, action: &str, number: u16) -> Result<Round> {
        let row = inspect(&self.container_id).await?;
        if row["Config"]["Labels"][TASK_LABEL] != "1"
            || row["Image"] != self.image
            || row["State"]["Running"] != true
            || row["State"]["StartedAt"] != self.started_at
            || row["State"]["Pid"] != self.pid
            || l2::runtime_id(&row)? != self.runtime
        {
            bail!("ARP task container identity changed");
        }
        let output = docker::cmd(&[
            "exec",
            &self.container_id,
            "python3",
            CONTROL,
            "--control",
            action,
            "--round",
            &number.to_string(),
        ])
        .await?;
        let response: Round =
            serde_json::from_str(&output).context("invalid ARP worker receipt")?;
        if response.number != number || response.runtime_id != self.runtime {
            bail!("ARP worker receipt identity mismatch");
        }
        Ok(response)
    }
}

async fn inspect(id: &str) -> Result<Value> {
    let rows: Vec<Value> = serde_json::from_str(&docker::cmd(&["inspect", id]).await?)?;
    rows.into_iter()
        .find(|row| row["Id"] == id)
        .context("ARP task container disappeared")
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Round {
    #[serde(rename = "round")]
    pub number: u16,
    #[serde(skip_serializing)]
    runtime_id: String,
    pub status: RoundStatus,
    pub sent: Option<bool>,
    pub elapsed_ms: Option<u64>,
    pub mapping: Option<Value>,
    pub negative_silent: Option<bool>,
    pub unexpected_responses: Option<u64>,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RoundStatus {
    Unknown,
    Pending,
    Mapped,
    Timeout,
    SendError,
}

impl Round {
    pub fn failed(number: u16, sent: Option<bool>, error: String) -> Self {
        Self {
            number,
            runtime_id: String::new(),
            status: RoundStatus::SendError,
            sent,
            elapsed_ms: None,
            mapping: None,
            negative_silent: None,
            unexpected_responses: None,
            error: Some(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arp_client::Link;

    #[tokio::test]
    #[ignore = "requires the local Docker daemon and the built ARP image"]
    async fn finite_resource_lifecycle() -> Result<()> {
        let mut settings = Settings::env()?;
        settings.arp_client_image = "protocol-target-lab/arp-client:0.3.0".into();
        let mut config = ArpClientConfig {
            timeout_ms: 250,
            ..ArpClientConfig::default()
        };
        if let Ok(interface) = std::env::var("PLAB_ARP_TEST_INTERFACE") {
            if !interface.starts_with("pltarp") {
                bail!("use the isolated test veth");
            }
            config.link = Link::HostInterface { interface };
        }
        let deployment = uuid::Uuid::new_v4().to_string();
        let instance = task_instance(&deployment);
        let result = async {
            let invalid = ArpClientConfig {
                timeout_ms: 0,
                ..config.clone()
            };
            assert!(
                Source::start(&settings, &deployment, &invalid, Some(1))
                    .await
                    .is_err()
            );
            assert!(
                docker::owned(&deployment, Some(&instance))
                    .await?
                    .is_empty()
            );
            let source = Source::start(&settings, &deployment, &config, Some(2)).await?;
            let status =
                l2::snapshot(&deployment, &instance, &source.container_id, &config).await?;
            assert_eq!(status["counters"]["queries_sent"], 0);
            assert_eq!(source.round("get", 1).await?.status, RoundStatus::Unknown);
            let _ = source.round("send", 1).await?;
            assert_eq!(source.round("get", 1).await?.sent, Some(true));
            assert_eq!(source.round("send", 1).await?.sent, Some(true));
            let status =
                l2::snapshot(&deployment, &instance, &source.container_id, &config).await?;
            assert_eq!(status["counters"]["queries_sent"], 1);
            docker::cmd(&["kill", &source.container_id]).await?;
            assert!(source.round("send", 2).await.is_err());
            Ok::<_, anyhow::Error>(())
        }
        .await;
        cleanup(&deployment).await?;
        result?;
        assert!(
            docker::owned(&deployment, Some(&instance))
                .await?
                .is_empty()
        );
        assert!(l2::network(&deployment, &instance).await?.is_none());
        Ok(())
    }
}
