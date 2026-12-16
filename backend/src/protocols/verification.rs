use super::{
    bfd::bfd_peer::verification as peer, config::ProtocolConfig,
    http::http_server::verification as http,
};
use crate::testing::{TestRequest, TestRun};
use anyhow::Result;
use serde_json::Value;
impl TestRequest {
    pub fn validate_for(&self, config: &ProtocolConfig) -> Result<()> {
        match config {
            ProtocolConfig::Http(_) => http::validate(self),
            ProtocolConfig::Bfd(c) => peer::validate(c, self),
        }
    }
    pub async fn preflight(
        &self,
        config: &ProtocolConfig,
        metadata: &Value,
        resource: &Value,
        image: &str,
        deployment: &str,
    ) -> Result<()> {
        match config {
            ProtocolConfig::Http(c) => http::check_assets(c, self, metadata, resource),
            ProtocolConfig::Bfd(c) => peer::preflight(c, resource, image, deployment).await,
        }
    }
}
pub enum Verification {
    Http,
    Bfd(peer::Identity),
}
impl Verification {
    pub async fn prepare(
        run: &TestRun,
        deployment: &str,
        image: &str,
        args: &mut Vec<String>,
    ) -> Result<Self> {
        match &run.applied_config {
            ProtocolConfig::Http(c) => {
                http::prepare(c, run, image, args);
                Ok(Self::Http)
            }
            ProtocolConfig::Bfd(c) => Ok(Self::Bfd(
                peer::prepare(c, run, deployment, image, args).await?,
            )),
        }
    }
    pub fn limits(&self) -> (u64, u64) {
        match self {
            Self::Http => http::LIMITS,
            Self::Bfd(_) => peer::LIMITS,
        }
    }
    pub async fn confirm(
        self,
        run: &TestRun,
        deployment: &str,
        target: &[Value],
        report: &mut Value,
    ) {
        if let (Self::Bfd(id), ProtocolConfig::Bfd(c)) = (self, &run.applied_config) {
            peer::confirm(c, run, deployment, target, id, report).await;
        }
    }
}
