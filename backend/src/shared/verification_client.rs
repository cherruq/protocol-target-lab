//! Adapter for roles using the bundled Python verification client.
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestRequest {
    pub method: String,
    pub path: String,
}

pub fn append_args(
    args: &mut Vec<String>,
    image: &str,
    request: &TestRequest,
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
