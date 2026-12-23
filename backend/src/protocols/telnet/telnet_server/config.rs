use crate::framework::Failure;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const CASES: [&str; 5] = ["CONNECT", "ECHO", "OPTIONS", "UNKNOWN_OPTION", "ALL"];
pub const PATH: &str = "session";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TelnetConfig {
    pub bind_ip: String,
    pub port: u16,
    pub banner: String,
    pub max_connections: u16,
    pub max_line_bytes: u32,
}

impl Default for TelnetConfig {
    fn default() -> Self {
        Self {
            bind_ip: "0.0.0.0".into(),
            port: 2323,
            banner: "Protocol Target Lab Telnet".into(),
            max_connections: 16,
            max_line_bytes: 4096,
        }
    }
}

impl TelnetConfig {
    pub fn patch(&self, value: Value) -> Result<Self> {
        serde_json::from_value::<TelnetConfigPatch>(value)
            .map_err(|error| Failure::invalid_input(format!("config.patch: {error}")))?
            .apply(self.clone())
    }

    pub fn validate(&self) -> Result<()> {
        let ip: std::net::Ipv4Addr = self
            .bind_ip
            .parse()
            .map_err(|_| Failure::invalid_input("config.bind_ip: expected an IPv4 address"))?;
        if ip.is_multicast() || ip.is_broadcast() {
            return Err(Failure::invalid_input(
                "config.bind_ip: expected a unicast or wildcard IPv4 address",
            ));
        }
        if self.port == 0 {
            return Err(Failure::invalid_input(
                "config.port: must be between 1 and 65535",
            ));
        }
        if self.banner.is_empty()
            || self.banner.len() > 256
            || self.banner.chars().any(|c| c.is_ascii_control())
        {
            return Err(Failure::invalid_input(
                "config.banner: expected 1..256 UTF-8 bytes without ASCII control characters",
            ));
        }
        if !(1..=128).contains(&self.max_connections) {
            return Err(Failure::invalid_input(
                "config.max_connections: expected 1..128 concurrent connections",
            ));
        }
        if !(64..=65536).contains(&self.max_line_bytes) {
            return Err(Failure::invalid_input(
                "config.max_line_bytes: expected 64..65536 application-line bytes excluding CRLF",
            ));
        }
        Ok(())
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
pub struct TelnetConfigPatch {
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
    pub banner: Option<String>,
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
    pub max_line_bytes: Option<u32>,
}

impl TelnetConfigPatch {
    pub fn apply(self, mut config: TelnetConfig) -> Result<TelnetConfig> {
        if self.bind_ip.is_none()
            && self.port.is_none()
            && self.banner.is_none()
            && self.max_connections.is_none()
            && self.max_line_bytes.is_none()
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
        if let Some(banner) = self.banner {
            config.banner = banner;
        }
        if let Some(max_connections) = self.max_connections {
            config.max_connections = max_connections;
        }
        if let Some(max_line_bytes) = self.max_line_bytes {
            config.max_line_bytes = max_line_bytes;
        }
        config.validate()?;
        Ok(config)
    }
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "implementation": "telnetlib3 4.0.3",
        "default": TelnetConfig::default(),
        "supported_features": ["IAC", "TTYPE", "NAWS", "TSPEED", "XDISPLOC", "NEW_ENVIRON"],
        "required": [
            "bind_ip",
            "port",
            "banner",
            "max_connections",
            "max_line_bytes"
        ],
        "properties": {
            "bind_ip": {"type": "string", "format": "ipv4", "default": "0.0.0.0"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535, "default": 2323},
            "banner": {
                "type": "string",
                "minLength": 1,
                "maxUtf8Bytes": 256,
                "default": "Protocol Target Lab Telnet"
            },
            "max_connections": {"type": "integer", "minimum": 1, "maximum": 128, "default": 16},
            "max_line_bytes": {"type": "integer", "minimum": 64, "maximum": 65536, "default": 4096}
        },
        "notes": [
            "Finite ECHO/INFO/CLOSE lab application; no system login or shell",
            "Banner has no ASCII control characters; input line bytes exclude CRLF"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;

    #[test]
    fn banner_utf8_and_input_line_bounds_are_strict() {
        let config = TelnetConfig::default();
        assert!(config.validate().is_ok());
        for banner in [
            "".into(),
            "a\r\nb".into(),
            "a\0b".into(),
            "a\u{7f}b".into(),
            "é".repeat(129),
        ] {
            assert!(
                TelnetConfig {
                    banner,
                    ..config.clone()
                }
                .validate()
                .is_err()
            );
        }
        assert!(
            TelnetConfig {
                banner: "é".repeat(128),
                max_connections: 1,
                max_line_bytes: 64,
                ..config.clone()
            }
            .validate()
            .is_ok()
        );
        for n in [0, 63, 65537] {
            assert!(
                TelnetConfig {
                    max_line_bytes: n,
                    ..config.clone()
                }
                .validate()
                .is_err()
            );
        }
    }

    #[test]
    fn patches_and_roundtrip_deserialization_reject_invalid_values() {
        let config = ProtocolConfig::from(TelnetConfig::default());
        let encoded = serde_json::to_value(&config).unwrap();
        assert_eq!(
            ProtocolConfig::deserialize_for("telnet_server", encoded)
                .unwrap()
                .role_id(),
            "telnet_server"
        );
        for patch in [
            json!({}),
            json!({"bind_ip": "224.0.0.1"}),
            json!({"bind_ip": "255.255.255.255"}),
            json!({"bind_ip": null}),
            json!({"port": 0}),
            json!({"banner": ""}),
            json!({"banner": "line1\nline2"}),
            json!({"banner": "界".repeat(86)}),
            json!({"max_connections": 0}),
            json!({"max_connections": 129}),
            json!({"max_line_bytes": 63}),
            json!({"max_line_bytes": 65537}),
            json!({"unknown": true}),
        ] {
            assert!(config.patch(patch.clone()).is_err(), "{patch}");
        }
        let updated = config
            .patch(json!({
                "banner": "Lab Telnet",
                "max_connections": 1,
                "max_line_bytes": 64
            }))
            .unwrap();
        let ProtocolConfig::Telnet(updated) = updated else {
            panic!("expected Telnet config");
        };
        assert_eq!(updated.banner, "Lab Telnet");
        assert_eq!(updated.max_connections, 1);
        assert_eq!(updated.max_line_bytes, 64);
    }
}
