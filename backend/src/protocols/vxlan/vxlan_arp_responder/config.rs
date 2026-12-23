use crate::framework::Failure;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const OBSERVER_HOST: &str = "127.0.0.1";
pub const OBSERVER_PORT: u16 = 18085;
pub const PATH: &str = "arp";
pub const CASES: [&str; 5] = [
    "ARP",
    "RESERVED_BITS",
    "REQUEST_THA",
    "INVALID_REQUEST",
    "ALL",
];
pub const RUNTIME_LABEL: &str = "io.protocol-target-lab.vxlan-runtime-id";
pub const MODES: [&str; 11] = [
    "normal",
    "silent",
    "wrong-vni",
    "clear-i",
    "wrong-eth-dst",
    "wrong-sha",
    "wrong-spa",
    "wrong-tha",
    "wrong-tpa",
    "short-header",
    "short-arp",
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum WireProfile {
    #[serde(rename = "vxlan-ipv4-arp")]
    Ipv4Arp,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "mode", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Scenario {
    Normal {},
    Silent {},
    WrongVni {},
    ClearI {},
    WrongEthDst {},
    WrongSha {},
    WrongSpa {},
    WrongTha {},
    WrongTpa {},
    ShortHeader {},
    ShortArp {},
}

impl Scenario {
    pub fn mode(&self) -> &'static str {
        match self {
            Self::Normal {} => "normal",
            Self::Silent {} => "silent",
            Self::WrongVni {} => "wrong-vni",
            Self::ClearI {} => "clear-i",
            Self::WrongEthDst {} => "wrong-eth-dst",
            Self::WrongSha {} => "wrong-sha",
            Self::WrongSpa {} => "wrong-spa",
            Self::WrongTha {} => "wrong-tha",
            Self::WrongTpa {} => "wrong-tpa",
            Self::ShortHeader {} => "short-header",
            Self::ShortArp {} => "short-arp",
        }
    }
}

pub fn mac_value(s: &str) -> Result<String> {
    let octets = s.split(':').collect::<Vec<_>>();
    if octets.len() != 6
        || octets
            .iter()
            .any(|x| x.len() != 2 || !x.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(Failure::invalid_input(
            "config.mac: expected six colon-separated hex octets",
        ));
    }
    let bytes = octets
        .iter()
        .map(|x| u8::from_str_radix(x, 16))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| Failure::invalid_input("config.mac: invalid hexadecimal octet"))?;
    if bytes[0] & 1 != 0 || bytes.iter().all(|b| *b == 0) {
        return Err(Failure::invalid_input(
            "config.mac: nonzero unicast required",
        ));
    }
    Ok(s.to_ascii_lowercase())
}

fn deserialize_mac<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<String, D::Error> {
    let value = String::deserialize(d)?;
    mac_value(&value).map_err(serde::de::Error::custom)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct VxlanConfig {
    pub wire_profile: WireProfile,
    pub bind_ip: String,
    pub port: u16,
    pub peer_ip: String,
    pub peer_port: u16,
    pub source_port: u16,
    pub vni: u32,
    pub inner_ip: String,
    #[serde(deserialize_with = "deserialize_mac")]
    pub inner_mac: String,
    pub requester_ip: String,
    #[serde(deserialize_with = "deserialize_mac")]
    pub requester_mac: String,
    pub reply_padding: u8,
    pub scenario: Scenario,
}

impl Default for VxlanConfig {
    fn default() -> Self {
        Self {
            wire_profile: WireProfile::Ipv4Arp,
            bind_ip: "127.0.0.1".into(),
            port: 4789,
            peer_ip: "127.0.0.2".into(),
            peer_port: 4789,
            source_port: 55029,
            vni: 1000,
            inner_ip: "198.18.0.20".into(),
            inner_mac: "02:00:00:00:00:20".into(),
            requester_ip: "198.18.0.10".into(),
            requester_mac: "02:00:00:00:00:10".into(),
            reply_padding: 0,
            scenario: Scenario::Normal {},
        }
    }
}

pub fn address(s: &str, allow_zero: bool) -> Result<std::net::Ipv4Addr> {
    let ip: std::net::Ipv4Addr = s
        .parse()
        .map_err(|_| Failure::invalid_input("config.ipv4: expected dotted unicast IPv4"))?;
    if ip.is_multicast()
        || ip.is_broadcast()
        || (ip.octets()[0] == 0 && !(allow_zero && ip.is_unspecified()))
    {
        return Err(Failure::invalid_input(
            "config.ipv4: expected unicast address; only requester_ip may be 0.0.0.0",
        ));
    }
    Ok(ip)
}

const FIELDS: [&str; 13] = [
    "wire_profile",
    "bind_ip",
    "port",
    "peer_ip",
    "peer_port",
    "source_port",
    "vni",
    "inner_ip",
    "inner_mac",
    "requester_ip",
    "requester_mac",
    "reply_padding",
    "scenario",
];

impl VxlanConfig {
    pub fn validate(&self) -> Result<()> {
        let a = address(&self.bind_ip, false)?;
        let b = address(&self.peer_ip, false)?;
        let inner = address(&self.inner_ip, false)?;
        let requester = address(&self.requester_ip, true)?;
        if self.port == 0
            || self.peer_port == 0
            || self.source_port < 49152
            || self.port == self.source_port
            || (a == b && [self.port, self.source_port].contains(&self.peer_port))
        {
            return Err(Failure::invalid_input(
                "config.ports: nonzero listen/peer and high source 49152..65535 required; same-IP listen/source/peer roles must not collide",
            ));
        }
        if self.vni > 0xffffff || ![0, 18].contains(&self.reply_padding) {
            return Err(Failure::invalid_input(
                "config.vni/reply_padding: vni 0..16777215 and reply_padding 0/18 required",
            ));
        }
        let inner_mac = mac_value(&self.inner_mac)?;
        let requester_mac = mac_value(&self.requester_mac)?;
        if inner == requester || inner_mac == requester_mac {
            return Err(Failure::invalid_input(
                "config.roles: inner/requester IP and MAC roles must differ",
            ));
        }
        if self.inner_mac != inner_mac || self.requester_mac != requester_mac {
            return Err(Failure::invalid_input(
                "config.mac: internal value must be normalized lowercase",
            ));
        }
        Ok(())
    }

    pub fn patch(&self, patch: Value) -> Result<Self> {
        let p = patch
            .as_object()
            .ok_or_else(|| Failure::invalid_input("config.patch: expected partial object"))?;
        if p.is_empty() {
            return Err(Failure::invalid_input("config.patch: empty object"));
        }
        let mut v = serde_json::to_value(self)?;
        for (k, val) in p {
            if !FIELDS.contains(&k.as_str()) || val.is_null() {
                return Err(Failure::invalid_input(format!(
                    "config.patch: unknown or null field {k}"
                )));
            }
            // Tagged scenarios are complete replacements, never merged across modes.
            v[k] = val.clone();
        }
        let c: Self = serde_json::from_value(v).map_err(|error| {
            Failure::invalid_input(format!(
                "config.patch: invalid VXLAN configuration: {error}"
            ))
        })?;
        c.validate()?;
        Ok(c)
    }

    pub fn observer_hash(&self) -> Result<String> {
        let canonical = serde_json::to_value(self)?;
        let encoded = serde_json::to_vec(&canonical)?;
        Ok(format!("{:x}", Sha256::digest(encoded)))
    }
}

pub fn schema() -> Value {
    let scenario = MODES
        .iter()
        .map(|m| {
            json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["mode"],
                "properties": {"mode": {"const": m}}
            })
        })
        .collect::<Vec<_>>();
    json!({
        "type": "object",
        "additionalProperties": false,
        "default": VxlanConfig::default(),
        "required": FIELDS,
        "properties": {
            "wire_profile": {"const": "vxlan-ipv4-arp"},
            "bind_ip": {"type": "string", "format": "ipv4"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535},
            "peer_ip": {"type": "string", "format": "ipv4"},
            "peer_port": {"type": "integer", "minimum": 1, "maximum": 65535},
            "source_port": {"type": "integer", "minimum": 49152, "maximum": 65535},
            "vni": {"type": "integer", "minimum": 0, "maximum": 16777215},
            "inner_ip": {"type": "string", "format": "ipv4"},
            "inner_mac": {"type": "string", "pattern": "^([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}$"},
            "requester_ip": {"type": "string", "format": "ipv4"},
            "requester_mac": {"type": "string", "pattern": "^([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}$"},
            "reply_padding": {"type": "integer", "enum": [0, 18]},
            "scenario": {"oneOf": scenario}
        },
        "notes": [
            "Finite IPv4 unicast VXLAN Ethernet/IPv4 ARP responder, not a learning bridge or IPv4/ICMP service",
            "Replies always use configured fixed peer_port, not Request source port; reserved bits and Request THA are ignored",
            "ALL verifies the current applied mode with 8 checks; eleven-mode coverage requires eleven configurations",
            "Readiness proves local socket/loop health, not a connected tunnel or LAN interoperability"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::ApiError, model::ProtocolConfig};
    use axum::http::StatusCode;

    #[test]
    fn role_boundaries_and_normalization() {
        let c = VxlanConfig::default();
        c.validate().unwrap();
        for patch in [
            json!({"vni": 0}),
            json!({"vni": 16777215, "reply_padding": 18}),
            json!({"requester_ip": "0.0.0.0"}),
            json!({"peer_ip": "127.0.0.1", "peer_port": 4790}),
            json!({"inner_mac": "02:AA:BB:CC:DD:20"}),
        ] {
            let n = c.patch(patch).unwrap();
            n.validate().unwrap();
        }
        assert_eq!(
            c.patch(json!({"inner_mac": "02:AA:BB:CC:DD:20"}))
                .unwrap()
                .inner_mac,
            "02:aa:bb:cc:dd:20"
        );
        for patch in [
            json!({}),
            json!({"vni": 16777216}),
            json!({"peer_ip": "127.0.0.1"}),
            json!({"peer_ip": "127.0.0.1", "peer_port": 55029}),
            json!({"port": 55029}),
            json!({"port": 0}),
            json!({"peer_port": 0}),
            json!({"source_port": 49151}),
            json!({"inner_ip": "0.0.0.0"}),
            json!({"requester_ip": "224.0.0.1"}),
            json!({"inner_mac": "01:00:00:00:00:20"}),
            json!({"inner_mac": "02:00:00:00:00:10"}),
            json!({"inner_mac": "00:00:00:00:00:00"}),
            json!({"inner_mac": "02:0:00:00:00:20"}),
            json!({"reply_padding": 17}),
            json!({"scenario": {"mode": "silent", "duration_ms": 1}}),
            json!({"scenario": {"mode": "normal", "mode_extra": 1}}),
            json!({"scenario": null}),
            json!({"vni": true}),
            json!({"wire_profile": "invalid"}),
            json!({"unknown": 1}),
        ] {
            let err = c.patch(patch.clone()).unwrap_err();
            let mapped = ApiError::from(err);
            assert_eq!(
                mapped.0,
                StatusCode::UNPROCESSABLE_ENTITY,
                "{patch}: {}",
                mapped.1
            );
        }
        for mode in MODES {
            let n = c.patch(json!({"scenario": {"mode": mode}})).unwrap();
            assert_eq!(n.scenario.mode(), mode);
            assert_eq!(n.patch(json!({"scenario": {"mode": "normal"}})).unwrap(), c);
        }
    }

    #[test]
    fn normalized_observer_hash_and_protocol_config_roundtrip() {
        let c = VxlanConfig::default()
            .patch(json!({"inner_mac": "02:AA:BB:CC:DD:20"}))
            .unwrap();
        let d = c.patch(json!({"inner_mac": "02:aa:bb:cc:dd:20"})).unwrap();
        assert_eq!(c.observer_hash().unwrap(), d.observer_hash().unwrap());

        let config = ProtocolConfig::from(c.clone());
        assert_eq!(config.role_id(), "vxlan_arp_responder");
        let encoded = serde_json::to_value(&config).unwrap();
        let decoded = ProtocolConfig::deserialize_for("vxlan_arp_responder", encoded).unwrap();
        assert_eq!(decoded.role_id(), "vxlan_arp_responder");
        assert_eq!(decoded.fingerprint(), config.fingerprint());

        let mut raw = serde_json::to_value(c).unwrap();
        raw.as_object_mut().unwrap().remove("wire_profile");
        assert!(serde_json::from_value::<VxlanConfig>(raw).is_err());
    }
}
