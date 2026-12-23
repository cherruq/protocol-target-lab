use crate::framework::Failure;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashSet, net::Ipv4Addr};

pub const CASES: [&str; 5] = [
    "CONNECT",
    "REGISTER_PUBLISH",
    "PREDEFINED_PUBLISH",
    "DISCOVERY",
    "ALL",
];
pub const PATH: &str = "plab/test";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PredefinedTopic {
    pub topic_id: u16,
    pub topic: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MqttSnConfig {
    pub bind_ip: String,
    pub port: u16,
    pub discovery_group: String,
    pub discovery_port: u16,
    pub gateway_id: u16,
    pub broker_host: String,
    pub broker_port: u16,
    pub predefined_topics: Vec<PredefinedTopic>,
}

impl Default for MqttSnConfig {
    fn default() -> Self {
        Self {
            bind_ip: "0.0.0.0".into(),
            port: 1884,
            discovery_group: "239.192.0.2".into(),
            discovery_port: 1885,
            gateway_id: 1,
            broker_host: "127.0.0.1".into(),
            broker_port: 28897,
            predefined_topics: vec![PredefinedTopic {
                topic_id: 1,
                topic: "plab/predefined".into(),
            }],
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Endpoint {
    pub role: &'static str,
    pub ip: Ipv4Addr,
    pub port: u16,
    pub transport: &'static str,
    pub shared: bool,
}

impl MqttSnConfig {
    pub fn patch(&self, value: Value) -> Result<Self> {
        serde_json::from_value::<MqttSnConfigPatch>(value)
            .map_err(|error| Failure::invalid_input(format!("config.patch: {error}")))?
            .apply(self.clone())
    }

    pub fn validate(&self) -> Result<()> {
        if self.bind_ip != "0.0.0.0" || self.broker_host != "127.0.0.1" {
            return Err(Failure::invalid_input(
                "config.bind_ip/config.broker_host: Paho listens on 0.0.0.0; the private broker must use 127.0.0.1",
            ));
        }
        if self.port == 0
            || self.discovery_port == 0
            || self.broker_port == 0
            || self.port == self.discovery_port
        {
            return Err(Failure::invalid_input(
                "config.port/config.discovery_port/config.broker_port: ports must be 1..65535; the two UDP ports must differ",
            ));
        }
        let group: Ipv4Addr = self.discovery_group.parse().map_err(|_| {
            Failure::invalid_input("config.discovery_group: expected IPv4 multicast group")
        })?;
        if !group.is_multicast() {
            return Err(Failure::invalid_input(
                "config.discovery_group: expected IPv4 multicast group",
            ));
        }
        if !(1..=255).contains(&self.gateway_id) {
            return Err(Failure::invalid_input("config.gateway_id: expected 1..255"));
        }
        if !(1..=16).contains(&self.predefined_topics.len()) {
            return Err(Failure::invalid_input(
                "config.predefined_topics: expected 1..16 mappings",
            ));
        }
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        for topic in &self.predefined_topics {
            if topic.topic.starts_with('$') {
                return Err(Failure::invalid_input(
                    "config.predefined_topics.topic: leading $ is excluded from this lab configuration to avoid private broker reserved namespaces",
                ));
            }
            if !(1..=65534).contains(&topic.topic_id)
                || !ids.insert(topic.topic_id)
                || !names.insert(&topic.topic)
            {
                return Err(Failure::invalid_input(
                    "config.predefined_topics: IDs 1..65534 and topic names must each be unique",
                ));
            }
            if topic.topic.is_empty()
                || topic.topic.len() > 128
                || !topic
                    .topic
                    .bytes()
                    .all(|b| (0x21..=0x7e).contains(&b) && ![b',', b'+', b'#'].contains(&b))
            {
                return Err(Failure::invalid_input(
                    "config.predefined_topics.topic: expected 1..128 visible ASCII bytes without whitespace, comma or wildcards",
                ));
            }
            if topic.topic == PATH || topic.topic.starts_with(&format!("{PATH}/")) {
                return Err(Failure::invalid_input(
                    "config.predefined_topics.topic: plab/test and its subtopics are reserved for client verification",
                ));
            }
        }
        Ok(())
    }

    pub fn endpoints(&self) -> [Endpoint; 3] {
        [
            Endpoint {
                role: "gateway",
                ip: Ipv4Addr::UNSPECIFIED,
                port: self.port,
                transport: "UDP",
                shared: false,
            },
            Endpoint {
                role: "discovery",
                ip: Ipv4Addr::UNSPECIFIED,
                port: self.discovery_port,
                transport: "UDP",
                shared: true,
            },
            Endpoint {
                role: "broker",
                ip: Ipv4Addr::LOCALHOST,
                port: self.broker_port,
                transport: "TCP",
                shared: false,
            },
        ]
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
pub struct MqttSnConfigPatch {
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
    pub discovery_group: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub discovery_port: Option<u16>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub gateway_id: Option<u16>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub broker_host: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub broker_port: Option<u16>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub predefined_topics: Option<Vec<PredefinedTopic>>,
}

impl MqttSnConfigPatch {
    pub fn apply(self, mut config: MqttSnConfig) -> Result<MqttSnConfig> {
        if self.bind_ip.is_none()
            && self.port.is_none()
            && self.discovery_group.is_none()
            && self.discovery_port.is_none()
            && self.gateway_id.is_none()
            && self.broker_host.is_none()
            && self.broker_port.is_none()
            && self.predefined_topics.is_none()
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
        if let Some(discovery_group) = self.discovery_group {
            config.discovery_group = discovery_group;
        }
        if let Some(discovery_port) = self.discovery_port {
            config.discovery_port = discovery_port;
        }
        if let Some(gateway_id) = self.gateway_id {
            config.gateway_id = gateway_id;
        }
        if let Some(broker_host) = self.broker_host {
            config.broker_host = broker_host;
        }
        if let Some(broker_port) = self.broker_port {
            config.broker_port = broker_port;
        }
        if let Some(predefined_topics) = self.predefined_topics {
            config.predefined_topics = predefined_topics;
        }
        config.validate()?;
        Ok(config)
    }
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "implementation": "Eclipse Paho MQTT-SN Gateway 1.5.1 + project capacity guard; private Mosquitto 2.0.18",
        "default": MqttSnConfig::default(),
        "validated_qos": [1],
        "properties": {
            "bind_ip": {"const": "0.0.0.0", "type": "string", "default": "0.0.0.0"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535, "default": 1884},
            "discovery_group": {"type": "string", "format": "ipv4", "default": "239.192.0.2"},
            "discovery_port": {"type": "integer", "minimum": 1, "maximum": 65535, "default": 1885},
            "gateway_id": {"type": "integer", "minimum": 1, "maximum": 255, "default": 1},
            "broker_host": {"const": "127.0.0.1", "type": "string", "default": "127.0.0.1"},
            "broker_port": {"type": "integer", "minimum": 1, "maximum": 65535, "default": 28897},
            "predefined_topics": {
                "type": "array",
                "minItems": 1,
                "maxItems": 16,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "topic_id": {"type": "integer", "minimum": 1, "maximum": 65534},
                        "topic": {"type": "string", "minLength": 1, "maxLength": 128}
                    },
                    "required": ["topic_id", "topic"]
                }
            }
        },
        "required": [
            "bind_ip",
            "port",
            "discovery_group",
            "discovery_port",
            "gateway_id",
            "broker_host",
            "broker_port",
            "predefined_topics"
        ],
        "notes": [
            "Host networking; exclusive gateway UDP, shared multicast discovery UDP, loopback-only private broker TCP",
            "UDP ports differ; predefined IDs and names are unique",
            "Predefined topics use visible ASCII excluding comma and wildcards, cannot start with $, and cannot use reserved plab/test or descendants",
            "Tests validate QoS 1 real broker delivery, discovery and same-ID reconnect; other native QoS modes are not accepted by this role",
            "Two fixed client IDs are reserved by tests; native client-table capacity is not a maximum concurrent connection setting",
            "Gateway and private broker are supervised inside one container, independent of any other workspace"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;

    #[test]
    fn strict_configuration_and_reserved_topics_match_native_csv_limits() {
        let c = MqttSnConfig::default();
        c.validate().unwrap();
        for name in [
            "",
            "has space",
            "has,comma",
            "wild/+",
            "wild/#",
            "中文",
            "plab/test",
            "plab/test/child",
            "$SYS/review",
            "$ordinary",
        ] {
            let mut bad = c.clone();
            bad.predefined_topics[0].topic = name.into();
            assert!(bad.validate().is_err(), "{name}");
        }
        let mut embedded = c.clone();
        embedded.predefined_topics[0].topic = "ordinary$dollar".into();
        embedded.validate().unwrap();

        let mut boundary = c.clone();
        boundary.gateway_id = 255;
        boundary.predefined_topics[0] = PredefinedTopic {
            topic_id: 65534,
            topic: "x".repeat(128),
        };
        boundary.validate().unwrap();

        boundary.predefined_topics[0].topic_id = 65535;
        assert!(boundary.validate().is_err());

        let mut dup = c.clone();
        dup.predefined_topics.push(dup.predefined_topics[0].clone());
        assert!(dup.validate().is_err());

        let mut same_udp = c.clone();
        same_udp.discovery_port = same_udp.port;
        assert!(same_udp.validate().is_err());

        let mut v = serde_json::to_value(c).unwrap();
        v["predefined_topics"][0]["topic_id"] = json!(true);
        assert!(serde_json::from_value::<MqttSnConfig>(v).is_err());
    }

    #[test]
    fn patches_and_roundtrip_deserialization_reject_invalid_values() {
        let config = ProtocolConfig::from(MqttSnConfig::default());
        let encoded = serde_json::to_value(&config).unwrap();
        assert_eq!(
            ProtocolConfig::deserialize_for("mqtt_sn_gateway", encoded)
                .unwrap()
                .role_id(),
            "mqtt_sn_gateway"
        );
        for patch in [
            json!({}),
            json!({"bind_ip": "127.0.0.1"}),
            json!({"broker_host": "0.0.0.0"}),
            json!({"port": 0}),
            json!({"port": null}),
            json!({"discovery_port": 1884}),
            json!({"discovery_group": "192.0.2.1"}),
            json!({"gateway_id": 0}),
            json!({"gateway_id": 256}),
            json!({"broker_port": 0}),
            json!({"predefined_topics": []}),
            json!({"unknown": true}),
        ] {
            assert!(config.patch(patch.clone()).is_err(), "{patch}");
        }
        let updated = config
            .patch(json!({
                "port": 18840,
                "discovery_port": 18841,
                "gateway_id": 77,
                "broker_port": 18840,
                "predefined_topics": [{"topic_id": 65534, "topic": "plab/custom"}]
            }))
            .unwrap();
        let ProtocolConfig::MqttSn(updated) = updated else {
            panic!("expected MqttSn config");
        };
        assert_eq!(updated.port, 18840);
        assert_eq!(updated.discovery_port, 18841);
        assert_eq!(updated.gateway_id, 77);
        assert_eq!(updated.broker_port, 18840);
        assert_eq!(updated.predefined_topics[0].topic, "plab/custom");
    }
}
