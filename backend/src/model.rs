use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub const DOCUMENT_VERSION: u32 = 5;
pub use crate::protocols::config::ProtocolConfig;
use sha2::{Digest, Sha256};
impl ProtocolConfig {
    pub fn fingerprint(&self) -> String {
        format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(self).expect("serializable config"))
        )
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Instance {
    pub id: String,
    pub role_id: String,
    pub runtime: String,
    pub enabled: bool,
    pub config: ProtocolConfig,
    pub applied_config: Option<ProtocolConfig>,
    pub error: Option<String>,
    #[serde(skip)]
    pub status: String,
    #[serde(skip)]
    pub runtime_error: Option<String>,
    #[serde(skip)]
    pub container_id: Option<String>,
    #[serde(skip)]
    pub current_operation: Option<Value>,
    #[serde(skip)]
    pub last_result: Option<Value>,
    #[serde(skip)]
    pub retry_count: u32,
    #[serde(skip)]
    pub retry_after: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawInstance {
    id: String,
    role_id: String,
    runtime: String,
    enabled: bool,
    config: Value,
    applied_config: Option<Value>,
    #[serde(default)]
    error: Option<String>,
}

impl<'de> Deserialize<'de> for Instance {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let raw = RawInstance::deserialize(deserializer)?;
        let config = ProtocolConfig::deserialize_for(&raw.role_id, raw.config)
            .map_err(serde::de::Error::custom)?;
        let applied_config = raw
            .applied_config
            .map(|value| ProtocolConfig::deserialize_for(&raw.role_id, value))
            .transpose()
            .map_err(serde::de::Error::custom)?;
        Ok(Self {
            id: raw.id,
            role_id: raw.role_id,
            runtime: raw.runtime,
            enabled: raw.enabled,
            config,
            applied_config,
            error: raw.error,
            status: String::new(),
            runtime_error: None,
            container_id: None,
            current_operation: None,
            last_result: None,
            retry_count: 0,
            retry_after: 0,
        })
    }
}
impl Instance {
    pub fn new(id: String, config: impl Into<ProtocolConfig>) -> Self {
        let config = config.into();
        Self {
            id,
            role_id: config.role_id().into(),
            runtime: "docker".into(),
            enabled: false,
            config,
            applied_config: None,
            error: None,
            status: "stopped".into(),
            runtime_error: None,
            container_id: None,
            current_operation: None,
            last_result: None,
            retry_count: 0,
            retry_after: 0,
        }
    }
    // A stopped workspace describes the next start, even after a previous run.
    pub fn target_config(&self) -> &ProtocolConfig {
        if self.status == "stopped" || (!self.enabled && self.container_id.is_none()) {
            &self.config
        } else {
            self.applied_config.as_ref().unwrap_or(&self.config)
        }
    }

    pub fn view(&self) -> Value {
        let mut value = serde_json::to_value(self).expect("serializable instance");
        let view = value.as_object_mut().expect("instance object");
        view.insert("status".into(), self.status.clone().into());
        view.insert(
            "error".into(),
            serde_json::to_value(self.runtime_error.as_ref().or(self.error.as_ref()))
                .expect("serializable instance error"),
        );
        view.insert(
            "container_id".into(),
            serde_json::to_value(&self.container_id).expect("serializable container identity"),
        );
        view.insert(
            "current_operation".into(),
            serde_json::to_value(&self.current_operation).expect("serializable current operation"),
        );
        view.insert(
            "last_result".into(),
            serde_json::to_value(&self.last_result).expect("serializable last result"),
        );
        value
    }
}
pub fn valid_instance_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 48
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && id.as_bytes()[0].is_ascii_alphanumeric()
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub schema_version: u32,
    pub deployment_id: String,
    pub instances: Vec<Instance>,
}
impl Document {
    pub fn new() -> Self {
        Self {
            schema_version: DOCUMENT_VERSION,
            deployment_id: uuid::Uuid::new_v4().to_string(),
            instances: crate::protocols::MODULES
                .iter()
                .filter_map(|m| m.service.map(|new| new()))
                .collect(),
        }
    }
    pub fn validate(&self) -> Result<()> {
        if self.schema_version != DOCUMENT_VERSION {
            bail!("unsupported schema_version {}", self.schema_version);
        }
        uuid::Uuid::parse_str(&self.deployment_id)?;
        let mut ids = std::collections::HashSet::new();
        let mut roles = std::collections::HashSet::new();
        for instance in &self.instances {
            if !valid_instance_id(&instance.id) || !ids.insert(&instance.id) {
                bail!("invalid or duplicate instance id");
            }
            if instance.runtime != "docker"
                || crate::protocols::published_module(&instance.role_id)
                    .and_then(|m| m.service)
                    .is_none()
                || instance.config.role_id() != instance.role_id
                || instance
                    .applied_config
                    .as_ref()
                    .is_some_and(|config| config.role_id() != instance.role_id)
            {
                bail!("unsupported protocol or runtime");
            }
            if !roles.insert(&instance.role_id) {
                bail!(
                    "multiple workspaces for role {}; keep one configuration after reviewing existing resources; no configuration or containers were changed",
                    instance.role_id
                );
            }
            instance.config.validate()?;
            if let Some(config) = &instance.applied_config {
                config.validate()?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_protocols_have_unique_disabled_defaults() {
        let document = Document::new();
        document.validate().unwrap();
        assert_eq!(
            document
                .instances
                .iter()
                .map(|instance| instance.role_id.as_str())
                .collect::<Vec<_>>(),
            [
                "http_server",
                "bfd_peer",
                "dlt645_meter",
                "rtp_receiver",
                "rtcp_receiver",
                "telnet_server",
                "mqtt_sn_gateway",
                "dns_server",
                "mqtt_broker",
                "iec104_server",
                "iec101_slave",
                "vxlan_arp_responder",
                "igmp_member",
                "mpls_icmp_echo_responder",
                "profinet_target"
            ]
        );
        assert!(
            document
                .instances
                .iter()
                .all(|instance| !instance.enabled && instance.applied_config.is_none())
        );
        for instance in &document.instances {
            let decoded = ProtocolConfig::deserialize_for(
                &instance.role_id,
                serde_json::to_value(&instance.config).unwrap(),
            )
            .unwrap();
            assert_eq!(decoded.role_id(), instance.role_id);
            assert_eq!(decoded.fingerprint(), instance.config.fingerprint());
        }
        let wrong_role = ProtocolConfig::deserialize_for(
            &document.instances[1].role_id,
            serde_json::to_value(&document.instances[0].config).unwrap(),
        );
        assert!(wrong_role.is_err());
    }

    #[test]
    fn document_rejects_duplicate_or_mismatched_roles() {
        let mut document = Document::new();
        let duplicate = document.instances[0].clone();
        document.instances.push(duplicate);
        assert!(document.validate().is_err());

        let mut document = Document::new();
        document.instances[0].role_id = "bfd_peer".into();
        assert!(document.validate().is_err());
    }
}
