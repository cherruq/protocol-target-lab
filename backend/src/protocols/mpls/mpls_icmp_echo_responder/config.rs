//! Finite single-label MPLS/IPv4 ICMP Echo software target configuration.
use crate::{
    framework::Failure,
    shared::l2::{canonical_unicast_ipv4, normalized_mac, validate_interface_name},
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::net::Ipv4Addr;

pub const OBSERVER_PORT: u16 = 18089;
pub const PATH: &str = "echo";
pub const CASES: [&str; 6] = [
    "ECHO",
    "TC_TTL",
    "PADDING",
    "INVALID_REQUEST",
    "ALL",
    "TX_BOUNDARY",
];
pub const RUNTIME_LABEL: &str = "io.protocol-target-lab.mpls-runtime-id";
pub const NETWORK_KIND: &str = "mpls-l2";
pub const IMAGE_SCHEMAS: [&str; 5] = ["request", "response", "client", "control", "observer"];
pub const TX_BOUNDARY_SCHEMA: &str = "io.protocol-target-lab.mpls-tx-boundary-schema";
pub const FILTER: [[u32; 4]; 4] = [
    [40, 0, 0, 12],
    [21, 0, 1, 0x8847],
    [6, 0, 0, 4_294_967_295],
    [6, 0, 0, 0],
];
pub const FILTER_HASH: &str = "2664965342338e0a1e0ef77583475f3467f8d5047cbe258cf3c8e0b5e5c157c2";
pub const CLIENT_BUDGET_MS: u64 = 30_000;
pub const EXECUTION_BUDGET_SECS: u64 = 40;
pub const CLEANUP_BUDGET_SECS: u64 = 5;

pub fn image_schemas_match(labels: &Value) -> bool {
    IMAGE_SCHEMAS
        .iter()
        .all(|kind| labels[format!("io.protocol-target-lab.mpls-{kind}-schema")] == "1")
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum WireProfile {
    #[serde(rename = "mpls-single-label-ipv4-icmp-echo")]
    SingleLabelIpv4IcmpEcho,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Link {
    DockerBridge {},
    HostInterface { interface: String },
}

impl Link {
    pub fn mode(&self) -> &'static str {
        match self {
            Self::DockerBridge {} => "docker-bridge",
            Self::HostInterface { .. } => "host-interface",
        }
    }

    pub fn is_bridge(&self) -> bool {
        matches!(self, Self::DockerBridge {})
    }

    pub fn interface(&self) -> &str {
        match self {
            Self::DockerBridge {} => "eth0",
            Self::HostInterface { interface } => interface,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Scenario {
    Normal {},
    Silent {},
    WrongEthSrc {},
    WrongEthDst {},
    WrongIpSrc {},
    WrongIpDst {},
    WrongId {},
    WrongSeq {},
    WrongPayload {},
    BadIpChecksum {},
    BadIcmpChecksum {},
    ShortEthernet {},
    ShortIpv4 {},
    ShortIcmp {},
}

impl Scenario {
    pub fn mode(&self) -> &'static str {
        match self {
            Self::Normal {} => "normal",
            Self::Silent {} => "silent",
            Self::WrongEthSrc {} => "wrong-eth-src",
            Self::WrongEthDst {} => "wrong-eth-dst",
            Self::WrongIpSrc {} => "wrong-ip-src",
            Self::WrongIpDst {} => "wrong-ip-dst",
            Self::WrongId {} => "wrong-id",
            Self::WrongSeq {} => "wrong-seq",
            Self::WrongPayload {} => "wrong-payload",
            Self::BadIpChecksum {} => "bad-ip-checksum",
            Self::BadIcmpChecksum {} => "bad-icmp-checksum",
            Self::ShortEthernet {} => "short-ethernet",
            Self::ShortIpv4 {} => "short-ipv4",
            Self::ShortIcmp {} => "short-icmp",
        }
    }
}

fn deserialize_mac<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<String, D::Error> {
    normalized_mac(&String::deserialize(d)?).map_err(serde::de::Error::custom)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MplsConfig {
    pub wire_profile: WireProfile,
    pub link: Link,
    #[serde(deserialize_with = "deserialize_mac")]
    pub source_mac: String,
    pub source_ip: String,
    #[serde(deserialize_with = "deserialize_mac")]
    pub client_mac: String,
    pub client_ip: String,
    pub label: u32,
    pub reply_ttl: u8,
    pub scenario: Scenario,
}

impl Default for MplsConfig {
    fn default() -> Self {
        Self {
            wire_profile: WireProfile::SingleLabelIpv4IcmpEcho,
            link: Link::DockerBridge {},
            source_mac: "02:00:00:00:58:20".into(),
            source_ip: "198.18.58.20".into(),
            client_mac: "02:00:00:00:58:10".into(),
            client_ip: "198.18.58.10".into(),
            label: 58,
            reply_ttl: 64,
            scenario: Scenario::Normal {},
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct TestBudget {
    pub phase_bounds_ms: Vec<u64>,
    pub total_ms: u64,
    pub checks: u64,
    pub quiet_ms: u64,
}

impl MplsConfig {
    pub fn validate(&self) -> Result<()> {
        if canonical_unicast_ipv4(&self.source_ip, "config.source_ip")?
            == canonical_unicast_ipv4(&self.client_ip, "config.client_ip")?
        {
            return Err(Failure::invalid_input(
                "config.roles: source and client IP must differ",
            ));
        }
        if self.source_mac != normalized_mac(&self.source_mac)?
            || self.client_mac != normalized_mac(&self.client_mac)?
            || self.source_mac == self.client_mac
        {
            return Err(Failure::invalid_input(
                "config.mac: distinct canonical source/client MAC required",
            ));
        }
        validate_interface_name(self.link.interface())?;
        if !(16..=1_048_575).contains(&self.label) || self.reply_ttl == 0 {
            return Err(Failure::invalid_input(
                "config.label/reply_ttl: label 16..1048575 and reply_ttl 1..255 required",
            ));
        }
        Ok(())
    }

    pub fn patch(&self, patch: Value) -> Result<Self> {
        let p = patch
            .as_object()
            .ok_or_else(|| Failure::invalid_input("config.patch: partial object required"))?;
        if p.is_empty() {
            return Err(Failure::invalid_input("config.patch: empty object"));
        }
        let mut v = serde_json::to_value(self)?;
        let obj = v
            .as_object_mut()
            .context("serializable MPLS config object")?;
        for (k, value) in p {
            if !obj.contains_key(k) || value.is_null() {
                return Err(Failure::invalid_input(format!(
                    "config.patch: unknown or null field {k}"
                )));
            }
            obj.insert(k.clone(), value.clone());
        }
        let c: Self = serde_json::from_value(v)
            .map_err(|e| Failure::invalid_input(format!("config.patch: {e}")))?;
        c.validate()?;
        Ok(c)
    }

    pub fn observer_hash(&self) -> Result<String> {
        let value = serde_json::to_value(self)?;
        let bytes = serde_json::to_vec(&value)?;
        Ok(format!("{:x}", Sha256::digest(bytes)))
    }

    pub fn cases(&self) -> Vec<&'static str> {
        CASES
            .iter()
            .copied()
            .filter(|m| *m != "TX_BOUNDARY" || self.scenario == Scenario::ShortEthernet {})
            .collect()
    }

    pub fn test_budget(&self, method: &str) -> Result<TestBudget> {
        self.validate()?;
        if !self.cases().contains(&method) {
            return Err(Failure::invalid_input(
                "config.test: choose an available MPLS case; TX_BOUNDARY requires applied short-ethernet",
            ));
        }
        let checks = if method == "TX_BOUNDARY" {
            6
        } else if method == "ALL" {
            8
        } else {
            2
        };
        Ok(TestBudget {
            phase_bounds_ms: vec![3000; checks as usize],
            total_ms: CLIENT_BUDGET_MS,
            checks,
            quiet_ms: 500,
        })
    }

    pub fn role_addresses(&self) -> Result<Vec<Ipv4Addr>> {
        let source = canonical_unicast_ipv4(&self.source_ip, "config.source_ip")?;
        let client = canonical_unicast_ipv4(&self.client_ip, "config.client_ip")?;
        let mut addresses = vec![source, client];
        let mutated = match self.scenario {
            Scenario::WrongIpSrc {} => Some(source),
            Scenario::WrongIpDst {} => Some(client),
            _ => None,
        };
        if let Some(ip) = mutated {
            let mut octets = ip.octets();
            octets[3] ^= 1;
            addresses.push(octets.into());
        }
        Ok(addresses)
    }
}

pub fn config_args(c: &MplsConfig) -> Result<Vec<String>> {
    c.validate()?;
    Ok(vec!["--config-json".into(), serde_json::to_string(c)?])
}

pub fn schema() -> Value {
    let scenarios = [
        "normal",
        "silent",
        "wrong-eth-src",
        "wrong-eth-dst",
        "wrong-ip-src",
        "wrong-ip-dst",
        "wrong-id",
        "wrong-seq",
        "wrong-payload",
        "bad-ip-checksum",
        "bad-icmp-checksum",
        "short-ethernet",
        "short-ipv4",
        "short-icmp",
    ]
    .iter()
    .map(|mode| {
        json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["mode"],
            "properties": {"mode": {"const": mode}}
        })
    })
    .collect::<Vec<_>>();
    let mac = json!({"type": "string", "pattern": "^[0-9a-fA-F]{2}(:[0-9a-fA-F]{2}){5}$"});
    json!({
        "type": "object",
        "additionalProperties": false,
        "default": MplsConfig::default(),
        "required": [
            "wire_profile",
            "link",
            "source_mac",
            "source_ip",
            "client_mac",
            "client_ip",
            "label",
            "reply_ttl",
            "scenario"
        ],
        "properties": {
            "wire_profile": {"const": "mpls-single-label-ipv4-icmp-echo"},
            "link": {
                "oneOf": [
                    {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["mode"],
                        "properties": {"mode": {"const": "docker-bridge"}}
                    },
                    {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["mode", "interface"],
                        "properties": {
                            "mode": {"const": "host-interface"},
                            "interface": {
                                "type": "string",
                                "pattern": "^[A-Za-z0-9_][A-Za-z0-9_.-]{0,14}$"
                            }
                        }
                    }
                ]
            },
            "source_mac": mac,
            "source_ip": {"type": "string", "format": "ipv4"},
            "client_mac": mac,
            "client_ip": {"type": "string", "format": "ipv4"},
            "label": {"type": "integer", "minimum": 16, "maximum": 1_048_575},
            "reply_ttl": {"type": "integer", "minimum": 1, "maximum": 255},
            "scenario": {"oneOf": scenarios}
        },
        "notes": [
            "Finite software MPLS single-label IPv4/ICMP Echo target; normal response is unlabelled IPv4",
            "No general MPLS router/label switching or host MPLS configuration",
            "ALL checks current applied scenario in 8 checks; TX submission and peer reception are separate",
            "13-byte short-ethernet may produce explicit per-request tx_error/environment_limited without killing the target",
            "Role IPs do not assign OS addresses; source and peer need real separate Ethernet endpoints"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_runtime_capabilities_are_required() {
        let labels = Value::Object(
            IMAGE_SCHEMAS
                .iter()
                .map(|kind| {
                    (
                        format!("io.protocol-target-lab.mpls-{kind}-schema"),
                        json!("1"),
                    )
                })
                .collect(),
        );
        assert!(image_schemas_match(&labels));
        for kind in IMAGE_SCHEMAS {
            let key = format!("io.protocol-target-lab.mpls-{kind}-schema");
            let mut missing = labels.clone();
            missing.as_object_mut().unwrap().remove(&key);
            assert!(!image_schemas_match(&missing), "missing {kind}");
            for bad in [json!("0"), json!(true), Value::Null] {
                let mut incompatible = labels.clone();
                incompatible[&key] = bad;
                assert!(!image_schemas_match(&incompatible), "incompatible {kind}");
            }
        }
    }

    #[test]
    fn strict_config_bounds_and_atomic_patch() {
        let c = MplsConfig::default();
        c.validate().unwrap();
        assert_eq!(c.test_budget("ALL").unwrap().checks, 8);
        assert!(c.test_budget("TX_BOUNDARY").is_err());
        let upper = c
            .patch(json!({
                "label": 1_048_575,
                "reply_ttl": 255,
                "source_mac": "02:AA:00:00:58:20"
            }))
            .unwrap();
        assert_eq!(upper.source_mac, "02:aa:00:00:58:20");
        for p in [
            json!({"label": 15}),
            json!({"label": 1_048_576}),
            json!({"label": true}),
            json!({"reply_ttl": 0}),
            json!({"reply_ttl": 256}),
            json!({"source_ip": "0.1.2.3"}),
            json!({"client_mac": c.source_mac}),
            json!({"link": {"mode": "docker-bridge", "interface": "eth0"}}),
            json!({"scenario": {"mode": "normal", "duration": 1}}),
            json!({"scenario": {"mode": "unknown"}}),
            json!({"wire_profile": null}),
        ] {
            assert!(c.patch(p.clone()).is_err(), "{p}");
        }
        let mut v = serde_json::to_value(c).unwrap();
        v.as_object_mut().unwrap().remove("wire_profile");
        assert!(serde_json::from_value::<MplsConfig>(v).is_err());
    }

    #[test]
    fn all_fourteen_scenarios_and_mutated_ips() {
        let c = MplsConfig::default();
        for mode in [
            "normal",
            "silent",
            "wrong-eth-src",
            "wrong-eth-dst",
            "wrong-ip-src",
            "wrong-ip-dst",
            "wrong-id",
            "wrong-seq",
            "wrong-payload",
            "bad-ip-checksum",
            "bad-icmp-checksum",
            "short-ethernet",
            "short-ipv4",
            "short-icmp",
        ] {
            let n = c.patch(json!({"scenario": {"mode": mode}})).unwrap();
            assert_eq!(n.scenario.mode(), mode);
            assert_eq!(
                n.role_addresses().unwrap().len(),
                if mode.starts_with("wrong-ip-") { 3 } else { 2 }
            );
            if mode == "short-ethernet" {
                assert_eq!(n.test_budget("TX_BOUNDARY").unwrap().checks, 6);
            } else {
                assert!(n.test_budget("TX_BOUNDARY").is_err());
            }
        }
        assert_eq!(
            format!("{:x}", Sha256::digest(serde_json::to_vec(&FILTER).unwrap())),
            FILTER_HASH
        );
    }
}
