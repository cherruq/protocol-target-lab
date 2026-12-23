use crate::framework::Failure;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const CASES: [&str; 5] = ["SR_SDES", "REPORT_BLOCKS", "SDES_ITEMS", "PADDING", "ALL"];
pub const PATH: &str = "session";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum PacketProfile {
    #[serde(rename = "sr-sdes")]
    SrSdes,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RtcpConfig {
    pub bind_ip: String,
    pub port: u16,
    pub max_packet_size: u32,
    pub packet_profile: PacketProfile,
}

impl Default for RtcpConfig {
    fn default() -> Self {
        Self {
            bind_ip: "0.0.0.0".into(),
            port: 5005,
            max_packet_size: 2048,
            packet_profile: PacketProfile::SrSdes,
        }
    }
}

impl RtcpConfig {
    pub fn patch(&self, value: Value) -> Result<Self> {
        serde_json::from_value::<RtcpConfigPatch>(value)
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
                "config.max_packet_size: must be between 64 and 65507 complete UDP bytes",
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
pub struct RtcpConfigPatch {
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
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub packet_profile: Option<PacketProfile>,
}

impl RtcpConfigPatch {
    pub fn apply(self, mut config: RtcpConfig) -> Result<RtcpConfig> {
        if self.bind_ip.is_none()
            && self.port.is_none()
            && self.max_packet_size.is_none()
            && self.packet_profile.is_none()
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
        if let Some(max_packet_size) = self.max_packet_size {
            config.max_packet_size = max_packet_size;
        }
        if let Some(packet_profile) = self.packet_profile {
            config.packet_profile = packet_profile;
        }
        config.validate()?;
        Ok(config)
    }
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "default": RtcpConfig::default(),
        "required": ["bind_ip", "port", "max_packet_size", "packet_profile"],
        "properties": {
            "bind_ip": {"type": "string", "format": "ipv4"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535},
            "max_packet_size": {"type": "integer", "minimum": 64, "maximum": 65507},
            "packet_profile": {"type": "string", "enum": ["sr-sdes"]}
        },
        "notes": [
            "Independent SR+SDES CNAME compound receiver; unsupported RTCP types rejected as profile limits; no RR/ACK",
            "Capacity counts complete UDP bytes; RTCP alignment makes maximum legal compound 65504 bytes",
            "Sender-declared counters are not actual receiver traffic statistics; NTP64 is exact hexadecimal"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;

    #[test]
    fn required_profile_and_config_bounds_are_strict() {
        let rtp_raw = r#"{"bind_ip":"0.0.0.0","port":5004,"max_packet_size":2048}"#;
        assert!(serde_json::from_str::<RtcpConfig>(rtp_raw).is_err());

        let config = ProtocolConfig::from(RtcpConfig::default());
        let encoded = serde_json::to_value(&config).unwrap();
        assert_eq!(
            ProtocolConfig::deserialize_for("rtcp_receiver", encoded)
                .unwrap()
                .role_id(),
            "rtcp_receiver"
        );
        for size in [64, 65507] {
            assert!(config.patch(json!({"max_packet_size": size})).is_ok());
        }
        assert!(config.patch(json!({"packet_profile": "sr-sdes"})).is_ok());

        for patch in [
            json!({}),
            json!({"packet_profile": "rr"}),
            json!({"packet_profile": null}),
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
        let updated = config.patch(json!({"port": 15005})).unwrap();
        let ProtocolConfig::Rtcp(rtcp) = updated else {
            panic!("expected RTCP config");
        };
        assert_eq!(rtcp.port, 15005);
        assert_eq!(rtcp.max_packet_size, 2048);
        assert_eq!(rtcp.packet_profile, PacketProfile::SrSdes);
        assert_eq!(rtcp.probe_ip(), "127.0.0.1");

        let mut full = serde_json::to_value(RtcpConfig::default()).unwrap();
        for key in ["bind_ip", "port", "max_packet_size", "packet_profile"] {
            let value = full.as_object_mut().unwrap().remove(key).unwrap();
            assert!(serde_json::from_value::<RtcpConfig>(full.clone()).is_err());
            full[key] = value;
        }
    }
}
