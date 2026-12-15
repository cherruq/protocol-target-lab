use super::{
    bfd_peer::{self, config::BfdConfig},
    http_server::{self, config::HttpConfig},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum ProtocolConfig {
    Http(HttpConfig),
    Bfd(BfdConfig),
}
impl From<HttpConfig> for ProtocolConfig {
    fn from(config: HttpConfig) -> Self {
        Self::Http(config)
    }
}
impl From<BfdConfig> for ProtocolConfig {
    fn from(config: BfdConfig) -> Self {
        Self::Bfd(config)
    }
}

impl ProtocolConfig {
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Http(config) => config.validate(),
            Self::Bfd(config) => config.validate(),
        }
    }
    pub fn role_id(&self) -> &'static str {
        match self {
            Self::Http(_) => http_server::MODULE.entry.role_id,
            Self::Bfd(_) => bfd_peer::MODULE.entry.role_id,
        }
    }
    pub fn patch(&self, value: Value) -> Result<Self> {
        match self {
            Self::Http(config) => Ok(config.patch(value)?.into()),
            Self::Bfd(config) => Ok(config.patch(value)?.into()),
        }
    }
}

impl ProtocolConfig {
    pub fn connection(&self) -> Value {
        match self {
            Self::Http(c) => super::http_server::connection(c),
            Self::Bfd(c) => super::bfd_peer::connection(c),
        }
    }
    pub fn verification(&self) -> Value {
        match self {
            Self::Http(_) => super::http_server::verification(),
            Self::Bfd(c) => super::bfd_peer::verification(c),
        }
    }
}

impl ProtocolConfig {
    pub fn matches_resource(&self, value: &Value) -> bool {
        match self {
            Self::Http(c) => http_server::runtime::matches_resource(c, value),
            Self::Bfd(_) => bfd_peer::config::container_matches(value),
        }
    }
    pub fn service_args(&self, image: String, args: &mut Vec<String>) -> Result<()> {
        match self {
            Self::Http(c) => http_server::runtime::service_args(c, image, args),
            Self::Bfd(c) => bfd_peer::runtime::service_args(c, image, args)?,
        }
        Ok(())
    }
    pub async fn probe(&self, deployment: &str, instance: &str, source_id: &str) -> Result<()> {
        match self {
            Self::Http(c) => http_server::runtime::probe(c, deployment, instance, source_id).await,
            Self::Bfd(c) => bfd_peer::runtime::probe(c, deployment, instance, source_id).await,
        }
    }
}
pub async fn preflight_port(
    config: &ProtocolConfig,
    own: Option<&ProtocolConfig>,
    own_id: Option<&str>,
) -> Result<()> {
    match config {
        ProtocolConfig::Http(c) => http_server::runtime::check_candidate(c, own).await,
        ProtocolConfig::Bfd(c) => bfd_peer::runtime::check_candidate(c, own, own_id).await,
    }
}
