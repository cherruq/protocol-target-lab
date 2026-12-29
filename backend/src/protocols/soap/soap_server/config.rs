use crate::framework::Failure;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::Ipv4Addr;

pub const CASES: [&str; 6] = ["WSDL", "SOAP11", "SOAP12", "FAULT", "TLS", "ALL"];
pub const MIN_BODY_BYTES: u32 = 1024;
pub const MAX_BODY_BYTES: u32 = 1024 * 1024;
pub const MAX_CONNECTIONS: u16 = 128;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum SoapVersion {
    #[serde(rename = "1.1")]
    V1_1,
    #[serde(rename = "1.2")]
    V1_2,
    #[serde(rename = "both")]
    Both,
}

impl SoapVersion {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::V1_1 => "1.1",
            Self::V1_2 => "1.2",
            Self::Both => "both",
        }
    }

    pub fn supports_11(self) -> bool {
        matches!(self, Self::V1_1 | Self::Both)
    }

    pub fn supports_12(self) -> bool {
        matches!(self, Self::V1_2 | Self::Both)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ResponseMode {
    Normal,
    SoapFault,
    HttpError,
    MalformedXml,
}

impl ResponseMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::SoapFault => "soap_fault",
            Self::HttpError => "http_error",
            Self::MalformedXml => "malformed_xml",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub role: &'static str,
    pub ip: Ipv4Addr,
    pub port: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SoapConfig {
    pub bind_ip: String,
    pub port: u16,
    pub tls_enabled: bool,
    pub tls_port: u16,
    pub service_path: String,
    pub soap_version: SoapVersion,
    pub response_mode: ResponseMode,
    pub max_connections: u16,
    pub max_body_bytes: u32,
}

impl Default for SoapConfig {
    fn default() -> Self {
        Self {
            bind_ip: "0.0.0.0".into(),
            port: 8080,
            tls_enabled: false,
            tls_port: 8443,
            service_path: "/soap".into(),
            soap_version: SoapVersion::Both,
            response_mode: ResponseMode::Normal,
            max_connections: 32,
            max_body_bytes: 65536,
        }
    }
}

pub fn valid_service_path(path: &str) -> bool {
    if !path.starts_with('/') || path.is_empty() || path.len() > 128 {
        return false;
    }
    if path == "/" {
        return true;
    }
    if path.ends_with('/') {
        return false;
    }
    path[1..].split('/').all(|segment| {
        !segment.is_empty()
            && segment != "."
            && segment != ".."
            && segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    })
}

impl SoapConfig {
    pub fn patch(&self, value: Value) -> Result<Self> {
        serde_json::from_value::<SoapConfigPatch>(value)
            .map_err(|error| Failure::invalid_input(format!("config.patch: {error}")))?
            .apply(self.clone())
    }

    pub fn validate(&self) -> Result<()> {
        let ip: Ipv4Addr = self
            .bind_ip
            .parse()
            .map_err(|_| Failure::invalid_input("config.bind_ip: expected an IPv4 address"))?;
        if ip.is_multicast() || ip.is_broadcast() {
            return Err(Failure::invalid_input(
                "config.bind_ip: expected a unicast or wildcard address",
            ));
        }
        if self.port == 0 {
            return Err(Failure::invalid_input(
                "config.port: must be between 1 and 65535",
            ));
        }
        if self.tls_port == 0 {
            return Err(Failure::invalid_input(
                "config.tls_port: must be between 1 and 65535",
            ));
        }
        if self.tls_enabled && self.tls_port == self.port {
            return Err(Failure::invalid_input(
                "config.tls_port: must differ from port when tls_enabled is true",
            ));
        }
        if !valid_service_path(&self.service_path) {
            return Err(Failure::invalid_input(
                "config.service_path: must start with '/', be 1..128 chars, and contain only safe ASCII path segments",
            ));
        }
        if !(1..=MAX_CONNECTIONS).contains(&self.max_connections) {
            return Err(Failure::invalid_input(
                "config.max_connections: must be between 1 and 128 concurrent connections",
            ));
        }
        if !(MIN_BODY_BYTES..=MAX_BODY_BYTES).contains(&self.max_body_bytes) {
            return Err(Failure::invalid_input(
                "config.max_body_bytes: must be between 1024 and 1048576 bytes",
            ));
        }
        Ok(())
    }

    pub fn needs_privileged_port(&self) -> bool {
        self.port < 1024 || (self.tls_enabled && self.tls_port < 1024)
    }

    pub fn endpoints(&self) -> Result<Vec<Endpoint>> {
        let ip: Ipv4Addr = self
            .bind_ip
            .parse()
            .map_err(|_| Failure::invalid_input("config.bind_ip: expected an IPv4 address"))?;
        let mut out = vec![Endpoint {
            role: "port",
            ip,
            port: self.port,
        }];
        if self.tls_enabled {
            out.push(Endpoint {
                role: "tls_port",
                ip,
                port: self.tls_port,
            });
        }
        Ok(out)
    }

    pub fn cases(&self) -> Vec<&'static str> {
        CASES
            .into_iter()
            .filter(|case| {
                (*case != "SOAP11" || self.soap_version.supports_11())
                    && (*case != "SOAP12" || self.soap_version.supports_12())
                    && (*case != "TLS" || self.tls_enabled)
            })
            .collect()
    }

    pub fn probe_ip(&self) -> &str {
        if self.bind_ip == "0.0.0.0" {
            "127.0.0.1"
        } else {
            &self.bind_ip
        }
    }
}

fn present<'de, D, T>(deserializer: D) -> std::result::Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SoapConfigPatch {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub bind_ip: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub port: Option<u16>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub tls_enabled: Option<bool>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub tls_port: Option<u16>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub service_path: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub soap_version: Option<SoapVersion>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub response_mode: Option<ResponseMode>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_connections: Option<u16>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_body_bytes: Option<u32>,
}

impl SoapConfigPatch {
    pub fn apply(self, mut config: SoapConfig) -> Result<SoapConfig> {
        if self.bind_ip.is_none()
            && self.port.is_none()
            && self.tls_enabled.is_none()
            && self.tls_port.is_none()
            && self.service_path.is_none()
            && self.soap_version.is_none()
            && self.response_mode.is_none()
            && self.max_connections.is_none()
            && self.max_body_bytes.is_none()
        {
            return Err(Failure::invalid_input(
                "config.patch: provide at least one configuration field",
            ));
        }
        if let Some(bind_ip) = self.bind_ip {
            config.bind_ip = bind_ip;
        }
        if let Some(port) = self.port {
            config.port = port;
        }
        if let Some(tls_enabled) = self.tls_enabled {
            config.tls_enabled = tls_enabled;
        }
        if let Some(tls_port) = self.tls_port {
            config.tls_port = tls_port;
        }
        if let Some(service_path) = self.service_path {
            config.service_path = service_path;
        }
        if let Some(soap_version) = self.soap_version {
            config.soap_version = soap_version;
        }
        if let Some(response_mode) = self.response_mode {
            config.response_mode = response_mode;
        }
        if let Some(max_connections) = self.max_connections {
            config.max_connections = max_connections;
        }
        if let Some(max_body_bytes) = self.max_body_bytes {
            config.max_body_bytes = max_body_bytes;
        }
        config.validate()?;
        Ok(config)
    }
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "default": SoapConfig::default(),
        "required": [
            "bind_ip",
            "port",
            "tls_enabled",
            "tls_port",
            "service_path",
            "soap_version",
            "response_mode",
            "max_connections",
            "max_body_bytes"
        ],
        "properties": {
            "bind_ip": {"type": "string", "format": "ipv4"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535},
            "tls_enabled": {"type": "boolean"},
            "tls_port": {"type": "integer", "minimum": 1, "maximum": 65535},
            "service_path": {
                "type": "string",
                "minLength": 1,
                "maxLength": 128,
                "pattern": "^/(?:[A-Za-z0-9._-]+(?:/[A-Za-z0-9._-]+)*)?$"
            },
            "soap_version": {"type": "string", "enum": ["1.1", "1.2", "both"]},
            "response_mode": {
                "type": "string",
                "enum": ["normal", "soap_fault", "http_error", "malformed_xml"]
            },
            "max_connections": {"type": "integer", "minimum": 1, "maximum": MAX_CONNECTIONS},
            "max_body_bytes": {
                "type": "integer",
                "minimum": MIN_BODY_BYTES,
                "maximum": MAX_BODY_BYTES
            }
        },
        "notes": [
            "Python standard-library SOAP 1.1/1.2 and WSDL 1.1 server with deterministic Ping, Echo, and Add operations",
            "When tls_enabled is true, tls_port must differ from port and serves the repository lab TLS certificate",
            "DOCTYPE and ENTITY declarations are strictly rejected to prevent XXE; response_mode supports fault/error/malformed XML testing"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;

    #[test]
    fn strict_configuration_and_case_gates_work() {
        let config = ProtocolConfig::from(SoapConfig::default());
        let encoded = serde_json::to_value(&config).unwrap();
        assert_eq!(
            ProtocolConfig::deserialize_for("soap_server", encoded)
                .unwrap()
                .role_id(),
            "soap_server"
        );
        for patch in [
            json!({}),
            json!({"bind_ip": "224.0.0.1"}),
            json!({"bind_ip": "255.255.255.255"}),
            json!({"port": 0}),
            json!({"tls_port": 0}),
            json!({"tls_enabled": true, "port": 8080, "tls_port": 8080}),
            json!({"service_path": "soap"}),
            json!({"service_path": "/soap/"}),
            json!({"service_path": "/../soap"}),
            json!({"service_path": "/soap?wsdl"}),
            json!({"soap_version": "2.0"}),
            json!({"response_mode": "invalid"}),
            json!({"max_connections": 0}),
            json!({"max_connections": 129}),
            json!({"max_body_bytes": 1023}),
            json!({"max_body_bytes": 1048577}),
            json!({"port": null}),
            json!({"unknown": 1}),
        ] {
            assert!(config.patch(patch.clone()).is_err(), "{patch}");
        }

        let defaults = SoapConfig::default();
        assert_eq!(
            defaults.cases(),
            vec!["WSDL", "SOAP11", "SOAP12", "FAULT", "ALL"]
        );
        assert!(!defaults.needs_privileged_port());

        let v11 = config.patch(json!({"soap_version": "1.1"})).unwrap();
        let ProtocolConfig::Soap(v11) = v11 else {
            panic!("expected Soap config");
        };
        assert_eq!(v11.cases(), vec!["WSDL", "SOAP11", "FAULT", "ALL"]);

        let v12_tls = config
            .patch(json!({
                "soap_version": "1.2",
                "tls_enabled": true,
                "tls_port": 443,
                "service_path": "/services/soap"
            }))
            .unwrap();
        let ProtocolConfig::Soap(v12_tls) = v12_tls else {
            panic!("expected Soap config");
        };
        assert_eq!(
            v12_tls.cases(),
            vec!["WSDL", "SOAP12", "FAULT", "TLS", "ALL"]
        );
        assert!(v12_tls.needs_privileged_port());
    }
}
