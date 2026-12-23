use crate::framework::Failure;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::Ipv4Addr;

pub const CASES: [&str; 7] = [
    "MQTT311_QOS0",
    "MQTT311_QOS1",
    "MQTT311_QOS2",
    "MQTT5_QOS0",
    "MQTT5_QOS1",
    "MQTT5_QOS2",
    "ALL",
];
pub const TEST_TOPIC: &str = "plab/test";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MqttConfig {
    pub bind_ip: String,
    pub port: u16,
    pub max_connections: u16,
    pub max_packet_size: u32,
}

impl Default for MqttConfig {
    fn default() -> Self {
        Self {
            bind_ip: "0.0.0.0".into(),
            port: 18883,
            max_connections: 32,
            max_packet_size: 1048576,
        }
    }
}

impl MqttConfig {
    pub fn patch(&self, value: Value) -> Result<Self> {
        serde_json::from_value::<MqttConfigPatch>(value)
            .map_err(|error| Failure::invalid_input(format!("config.patch: {error}")))?
            .apply(self.clone())
    }

    pub fn probe_ip(&self) -> &str {
        if self.bind_ip == "0.0.0.0" {
            "127.0.0.1"
        } else {
            &self.bind_ip
        }
    }

    pub fn validate(&self) -> Result<()> {
        let ip: Ipv4Addr = self
            .bind_ip
            .parse()
            .map_err(|_| Failure::invalid_input("config.bind_ip: expected IPv4 address"))?;
        if ip.is_multicast() || ip.is_broadcast() || self.port == 0 {
            return Err(Failure::invalid_input(
                "config.bind_ip/config.port: expected unicast/wildcard IPv4 and port 1..65535",
            ));
        }
        if !(1..=128).contains(&self.max_connections) {
            return Err(Failure::invalid_input(
                "config.max_connections: expected 1..128",
            ));
        }
        if !(128..=1048576).contains(&self.max_packet_size) {
            return Err(Failure::invalid_input(
                "config.max_packet_size: expected 128..1048576 bytes",
            ));
        }
        Ok(())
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
pub struct MqttConfigPatch {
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
    pub max_connections: Option<u16>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_packet_size: Option<u32>,
}

impl MqttConfigPatch {
    pub fn apply(self, mut config: MqttConfig) -> Result<MqttConfig> {
        if self.bind_ip.is_none()
            && self.port.is_none()
            && self.max_connections.is_none()
            && self.max_packet_size.is_none()
        {
            return Err(Failure::invalid_input(
                "config.patch: provide at least one configuration field",
            ));
        }
        if let Some(ip) = self.bind_ip {
            config.bind_ip = ip;
        }
        if let Some(port) = self.port {
            config.port = port;
        }
        if let Some(max_connections) = self.max_connections {
            config.max_connections = max_connections;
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
        "implementation": "Mosquitto 2.0.18 + packet-size backports",
        "supported_versions": ["3.1.1", "5.0"],
        "supported_qos": [0, 1, 2],
        "default": MqttConfig::default(),
        "properties": {
            "bind_ip": {"type": "string", "format": "ipv4", "default": "0.0.0.0"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535, "default": 18883},
            "max_connections": {"type": "integer", "minimum": 1, "maximum": 128, "default": 32},
            "max_packet_size": {"type": "integer", "minimum": 128, "maximum": 1048576, "default": 1048576}
        },
        "required": ["bind_ip", "port", "max_connections", "max_packet_size"]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;

    #[test]
    fn mqtt_limits_and_types_are_strict() {
        let base = MqttConfig::default();
        assert!(base.validate().is_ok());
        for value in [0, 129] {
            assert!(
                MqttConfig {
                    max_connections: value,
                    ..base.clone()
                }
                .validate()
                .is_err()
            );
        }
        for value in [0, 127, 1048577] {
            assert!(
                MqttConfig {
                    max_packet_size: value,
                    ..base.clone()
                }
                .validate()
                .is_err()
            );
        }
        for bind_ip in ["224.0.0.1", "255.255.255.255", "::1", "not-an-ip"] {
            assert!(
                MqttConfig {
                    bind_ip: bind_ip.into(),
                    ..base.clone()
                }
                .validate()
                .is_err()
            );
        }
        assert!(
            MqttConfig {
                max_connections: 1,
                max_packet_size: 128,
                ..base.clone()
            }
            .validate()
            .is_ok()
        );
        for patch in [
            json!({"port": null}),
            json!({"records": []}),
            json!({"max_connections": 1.5}),
        ] {
            let mut value = serde_json::to_value(&base).unwrap();
            for (key, val) in patch.as_object().unwrap() {
                value[key] = val.clone();
            }
            assert!(serde_json::from_value::<MqttConfig>(value).is_err());
        }
    }

    #[test]
    fn patches_are_atomic_and_roundtrip_through_protocol_config() {
        let base = ProtocolConfig::from(MqttConfig::default());
        let encoded = serde_json::to_value(&base).unwrap();
        let decoded = ProtocolConfig::deserialize_for("mqtt_broker", encoded).unwrap();
        assert_eq!(decoded.role_id(), "mqtt_broker");

        let patched = base
            .patch(json!({"bind_ip": "127.0.0.1", "port": 18884, "max_connections": 2, "max_packet_size": 128}))
            .unwrap();
        let ProtocolConfig::Mqtt(config) = patched else {
            panic!("MQTT variant lost");
        };
        assert_eq!(config.bind_ip, "127.0.0.1");
        assert_eq!(config.port, 18884);
        assert_eq!(config.max_connections, 2);
        assert_eq!(config.max_packet_size, 128);

        for invalid in [
            json!({}),
            json!({"port": null}),
            json!({"unknown_field": 1}),
            json!({"max_connections": 0}),
            json!({"max_packet_size": 127}),
            json!({"bind_ip": "224.0.0.1"}),
        ] {
            assert!(base.patch(invalid.clone()).is_err(), "{invalid}");
        }
    }
}
