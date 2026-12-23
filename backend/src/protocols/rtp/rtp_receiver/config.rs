use crate::framework::Failure;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const CASES: [&str; 5] = ["BASIC", "CSRC_EXTENSION", "PADDING", "SEQUENCE", "ALL"];
pub const PATH: &str = "stream";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RtpConfig {
    pub bind_ip: String,
    pub port: u16,
    pub max_packet_size: u32,
}

impl Default for RtpConfig {
    fn default() -> Self {
        Self {
            bind_ip: "0.0.0.0".into(),
            port: 5004,
            max_packet_size: 2048,
        }
    }
}

impl RtpConfig {
    pub fn patch(&self, value: Value) -> Result<Self> {
        serde_json::from_value::<RtpConfigPatch>(value)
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
                "config.bind_ip: expected a unicast or wildcard address",
            ));
        }
        if self.port == 0 {
            return Err(Failure::invalid_input(
                "config.port: must be between 1 and 65535",
            ));
        }
        if !(64..=65507).contains(&self.max_packet_size) {
            return Err(Failure::invalid_input(
                "config.max_packet_size: must be between 64 and 65507 bytes (complete UDP payload)",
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
pub struct RtpConfigPatch {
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
    pub max_packet_size: Option<u32>,
}

impl RtpConfigPatch {
    pub fn apply(self, mut config: RtpConfig) -> Result<RtpConfig> {
        if self.bind_ip.is_none() && self.port.is_none() && self.max_packet_size.is_none() {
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
        if let Some(max_packet_size) = self.max_packet_size {
            config.max_packet_size = max_packet_size;
        }
        config.validate()?;
        Ok(config)
    }
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "default": RtpConfig::default(),
        "required": ["bind_ip", "port", "max_packet_size"],
        "properties": {
            "bind_ip": {"type": "string", "format": "ipv4"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535},
            "max_packet_size": {"type": "integer", "minimum": 64, "maximum": 65507}
        },
        "notes": [
            "RTPv2 structural receiver with opaque payload; no RTP response or media decoding",
            "max_packet_size limits the complete UDP payload, not a minimum RTP header size",
            "Client success requires fresh received evidence from a private, read-only loopback receiver observer"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;

    #[test]
    fn full_and_partial_config_bounds_are_strict() {
        let config = ProtocolConfig::from(RtpConfig::default());
        let encoded = serde_json::to_value(&config).unwrap();
        assert_eq!(
            ProtocolConfig::deserialize_for("rtp_receiver", encoded)
                .unwrap()
                .role_id(),
            "rtp_receiver"
        );
        for size in [64, 65507] {
            assert!(config.patch(json!({"max_packet_size": size})).is_ok());
        }
        for patch in [
            json!({}),
            json!({"max_packet_size": 63}),
            json!({"max_packet_size": 65508}),
            json!({"max_packet_size": true}),
            json!({"port": 0}),
            json!({"port": 65536}),
            json!({"bind_ip": "239.1.1.1"}),
            json!({"bind_ip": "255.255.255.255"}),
            json!({"observer_host": "127.0.0.1"}),
            json!({"port": null}),
        ] {
            assert!(config.patch(patch.clone()).is_err(), "{patch}");
        }
        let updated = config.patch(json!({"port": 15004})).unwrap();
        let ProtocolConfig::Rtp(rtp) = updated else {
            panic!("expected RTP config");
        };
        assert_eq!(rtp.port, 15004);
        assert_eq!(rtp.max_packet_size, 2048);
        assert_eq!(rtp.probe_ip(), "127.0.0.1");

        let mut full = serde_json::to_value(RtpConfig::default()).unwrap();
        for key in ["bind_ip", "port", "max_packet_size"] {
            let value = full.as_object_mut().unwrap().remove(key).unwrap();
            assert!(serde_json::from_value::<RtpConfig>(full.clone()).is_err());
            full[key] = value;
        }
    }
}
