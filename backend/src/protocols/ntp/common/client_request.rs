use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::IpAddr;

pub const MIN_TIMEOUT_MS: u32 = 200;
pub const MAX_TIMEOUT_MS: u32 = 15_000;
pub const MIN_COUNT: u16 = 1;
pub const MAX_COUNT: u16 = 100;
pub const MIN_INTERVAL_MS: u32 = 0;
pub const MAX_INTERVAL_MS: u32 = 5_000;

#[derive(Clone, Copy, Debug)]
pub struct NtpClientSpec {
    pub role_id: &'static str,
    pub display_name: &'static str,
    pub rfc_label: &'static str,
    pub purpose_value: &'static str,
    pub container_prefix: &'static str,
    pub worker_entry: &'static str,
    pub allowed_versions: &'static [u8],
    pub default_version: u8,
    pub default_port: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputError {
    pub field: &'static str,
    pub message: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Form {
    pub host: String,
    pub port: u16,
    pub version: u8,
    pub timeout_ms: u32,
    pub count: u16,
    pub interval_ms: u32,
}

impl Form {
    pub fn default_for(spec: &NtpClientSpec) -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: spec.default_port,
            version: spec.default_version,
            timeout_ms: 2000,
            count: 1,
            interval_ms: 0,
        }
    }

    pub fn validate(&self, spec: &NtpClientSpec) -> Result<(), InputError> {
        if !valid_host(&self.host) {
            return Err(InputError {
                field: "host",
                message: "目标主机必须是有效的单播 IP 地址或主机名。",
            });
        }
        if self.port == 0 {
            return Err(InputError {
                field: "port",
                message: "目标端口必须在 1 到 65535 之间。",
            });
        }
        if !spec.allowed_versions.contains(&self.version) {
            return Err(InputError {
                field: "version",
                message: "不支持的协议版本号。",
            });
        }
        if !(MIN_TIMEOUT_MS..=MAX_TIMEOUT_MS).contains(&self.timeout_ms) {
            return Err(InputError {
                field: "timeout_ms",
                message: "超时时间必须在 200 到 15000 毫秒之间。",
            });
        }
        if !(MIN_COUNT..=MAX_COUNT).contains(&self.count) {
            return Err(InputError {
                field: "count",
                message: "发送次数必须在 1 到 100 之间。",
            });
        }
        if !(MIN_INTERVAL_MS..=MAX_INTERVAL_MS).contains(&self.interval_ms) {
            return Err(InputError {
                field: "interval_ms",
                message: "发送间隔必须在 0 到 5000 毫秒之间。",
            });
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AttemptError {
    pub kind: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Attempt {
    pub responded: bool,
    pub version: Option<u8>,
    pub mode: Option<u8>,
    pub stratum: Option<u8>,
    pub leap: Option<u8>,
    pub ref_id: Option<String>,
    pub offset_ms: Option<f64>,
    pub delay_ms: Option<f64>,
    pub root_delay_ms: Option<f64>,
    pub root_dispersion_ms: Option<f64>,
    pub tx_timestamp: Option<String>,
    pub elapsed_ms: u64,
    pub error: Option<AttemptError>,
}

fn valid_host(host: &str) -> bool {
    if host.is_empty() || host.trim() != host || host.len() > 253 {
        return false;
    }
    if host
        .bytes()
        .any(|b| b.is_ascii_whitespace() || b < 0x20 || b == 0x7f)
        || host.contains(['/', '@', '\\'])
    {
        return false;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return !ip.is_unspecified()
            && !ip.is_multicast()
            && !matches!(ip, IpAddr::V4(v4) if v4 == std::net::Ipv4Addr::BROADCAST);
    }
    let trimmed = host.strip_suffix('.').unwrap_or(host);
    !trimmed.is_empty()
        && trimmed.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

pub fn limits(spec: &NtpClientSpec) -> Value {
    json!({
        "versions": spec.allowed_versions,
        "default_version": spec.default_version,
        "default_port": spec.default_port,
        "min_timeout_ms": MIN_TIMEOUT_MS,
        "max_timeout_ms": MAX_TIMEOUT_MS,
        "min_count": MIN_COUNT,
        "max_count": MAX_COUNT,
        "min_interval_ms": MIN_INTERVAL_MS,
        "max_interval_ms": MAX_INTERVAL_MS
    })
}

pub fn schema(spec: &NtpClientSpec) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "limits": limits(spec),
        "required": [
            "host",
            "port",
            "version",
            "timeout_ms",
            "count",
            "interval_ms"
        ],
        "properties": {
            "host": {"type": "string", "minLength": 1, "maxLength": 253, "default": "127.0.0.1"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535, "default": spec.default_port},
            "version": {"type": "integer", "enum": spec.allowed_versions, "default": spec.default_version},
            "timeout_ms": {"type": "integer", "minimum": MIN_TIMEOUT_MS, "maximum": MAX_TIMEOUT_MS, "default": 2000},
            "count": {"type": "integer", "minimum": MIN_COUNT, "maximum": MAX_COUNT, "default": 1},
            "interval_ms": {"type": "integer", "minimum": MIN_INTERVAL_MS, "maximum": MAX_INTERVAL_MS, "default": 0}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_CLIENT: NtpClientSpec = NtpClientSpec {
        role_id: "sample_query_client",
        display_name: "Sample Client",
        rfc_label: "RFC 4330 SNTPv4",
        purpose_value: "sample-query-request",
        container_prefix: "plab-sc",
        worker_entry: "run_sntp_query.py",
        allowed_versions: &[3, 4],
        default_version: 4,
        default_port: 123,
    };

    #[test]
    fn validates_form_fields_and_version_bounds() {
        let form = Form::default_for(&SAMPLE_CLIENT);
        assert!(form.validate(&SAMPLE_CLIENT).is_ok());

        for bad in [
            json!({"host": "0.0.0.0"}),
            json!({"host": "255.255.255.255"}),
            json!({"host": " 127.0.0.1 "}),
            json!({"port": 0}),
            json!({"version": 2}),
            json!({"version": 5}),
            json!({"timeout_ms": 199}),
            json!({"timeout_ms": 15001}),
            json!({"count": 0}),
            json!({"count": 101}),
            json!({"interval_ms": 5001}),
        ] {
            let mut merged = serde_json::to_value(Form::default_for(&SAMPLE_CLIENT)).unwrap();
            for (k, v) in bad.as_object().unwrap() {
                merged[k] = v.clone();
            }
            let parsed: Form = serde_json::from_value(merged).unwrap();
            assert!(parsed.validate(&SAMPLE_CLIENT).is_err(), "{bad}");
        }
    }
}
