//! Optional adapter for roles using the bundled Python verification client.
use crate::framework::Failure;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MethodPathRequest {
    pub method: String,
    pub path: String,
}

impl MethodPathRequest {
    pub fn parse(value: &Value) -> Result<Self> {
        serde_json::from_value(value.clone())
            .map_err(|error| Failure::invalid_input(format!("config.test: {error}")))
    }
}

pub fn append_args(
    args: &mut Vec<String>,
    image: &str,
    request: &MethodPathRequest,
    host: &str,
    port: u16,
) {
    args.extend([
        "--entrypoint".into(),
        "python3".into(),
        image.into(),
        "-u".into(),
        "/opt/protocol-target-lab/client.py".into(),
        "--method".into(),
        request.method.clone(),
        "--path".into(),
        request.path.clone(),
        "--host".into(),
        host.into(),
        "--port".into(),
        port.to_string(),
    ]);
}
