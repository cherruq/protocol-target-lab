//! Three concurrent PROFINET lab nodes: native p-net DCP and two software PTCP nodes.
use crate::{framework::Failure, shared::l2::normalized_mac};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::net::Ipv4Addr;

pub const OBSERVER_PORT: u16 = 18087;
pub const PATH: &str = "suite";
pub const RUNTIME_LABEL: &str = "io.protocol-target-lab.profinet-runtime-id";
pub const NETWORK_KIND: &str = "profinet-data";
pub const CASES: [&str; 10] = [
    "DCP_READ",
    "PTCP_N_DELAY",
    "PTCP_F_DELAY",
    "PTCP_SYNC",
    "PTCP_SYNC_FOLLOW_UP",
    "PTCP_ANNOUNCE",
    "ALL",
    "DCP_WRITE_STATION_TEMP",
    "DCP_WRITE_IP_TEMP",
    "DCP_SIGNAL",
];
pub const IMAGE_SCHEMAS: [&str; 6] = [
    "request", "response", "client", "control", "observer", "native",
];
pub const NATIVE_ABI: &str = "pnet-v0.2.0-linux-x86_64-v1";
pub const CLIENT_BUDGET_MS: u64 = 90_000;
pub const EXECUTION_BUDGET_SECS: u64 = 100;
pub const CLEANUP_BUDGET_SECS: u64 = 10;

pub fn image_schemas_match(labels: &Value) -> bool {
    IMAGE_SCHEMAS
        .iter()
        .all(|s| labels[format!("io.protocol-target-lab.profinet-{s}-schema")] == "1")
        && labels["io.protocol-target-lab.profinet-native-abi"] == NATIVE_ABI
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum WireProfile {
    #[serde(rename = "pnet-dcp-ptcp-lab-v1")]
    PnetDcpPtcpLabV1,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Link {
    OwnedDataL2 {},
}

impl Link {
    pub fn mode(&self) -> &'static str {
        "owned-data-l2"
    }
}

fn deserialize_mac<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<String, D::Error> {
    normalized_mac(&String::deserialize(d)?).map_err(serde::de::Error::custom)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct IpSuite {
    pub ip: String,
    pub netmask: String,
    pub gateway: String,
}

fn ipv4(s: &str) -> Result<u32> {
    let a: Ipv4Addr = s
        .parse()
        .map_err(|_| Failure::invalid_input("config.ip_suite: canonical dotted IPv4 required"))?;
    if a.to_string() != s {
        return Err(Failure::invalid_input(
            "config.ip_suite: canonical dotted IPv4 required",
        ));
    }
    Ok(u32::from(a))
}

impl IpSuite {
    pub fn validate(&self) -> Result<()> {
        let i = ipv4(&self.ip)?;
        let m = ipv4(&self.netmask)?;
        let g = ipv4(&self.gateway)?;
        if i == 0 && m == 0 && g == 0 {
            return Ok(());
        }
        let valid = |v: u32| v >> 24 != 0 && v >> 24 < 224 && v >> 24 != 127 && v != u32::MAX;
        if !valid(i) || m == 0 || (!m).wrapping_add(1) & !m != 0 {
            return Err(Failure::invalid_input(
                "config.ip_suite: unicast IP and contiguous /1..32 mask required",
            ));
        }
        let host = i & !m;
        if host == 0 || host == !m {
            return Err(Failure::invalid_input(
                "config.ip_suite: network/broadcast host forbidden",
            ));
        }
        if g != 0
            && (!valid(g) || (g & m) != (i & m) || (m != u32::MAX && (g & !m == 0 || g & !m == !m)))
        {
            return Err(Failure::invalid_input(
                "config.ip_suite: gateway zero or same-subnet unicast required",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DcpConfig {
    #[serde(deserialize_with = "deserialize_mac")]
    pub mac: String,
    pub initial_station_name: String,
    pub initial_ip_suite: IpSuite,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Scenario {
    Good {},
    WrongSeq {},
    MissingFollowUp {},
    BadTlv {},
    WrongPort {},
    OldSeqFirst {},
    TruncatedFollowUp {},
    FollowUpReserved {},
    FollowUpPadding {},
    FollowUpDuplicatePort {},
    FollowUpBadEnd {},
}

impl Scenario {
    pub fn mode(&self) -> &'static str {
        match self {
            Self::Good {} => "good",
            Self::WrongSeq {} => "wrong-seq",
            Self::MissingFollowUp {} => "missing-follow-up",
            Self::BadTlv {} => "bad-tlv",
            Self::WrongPort {} => "wrong-port",
            Self::OldSeqFirst {} => "old-seq-first",
            Self::TruncatedFollowUp {} => "truncated-follow-up",
            Self::FollowUpReserved {} => "follow-up-reserved",
            Self::FollowUpPadding {} => "follow-up-padding",
            Self::FollowUpDuplicatePort {} => "follow-up-duplicate-port",
            Self::FollowUpBadEnd {} => "follow-up-bad-end",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PtcpN {
    #[serde(deserialize_with = "deserialize_mac")]
    pub mac: String,
    pub scenario: Scenario,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PtcpF {
    #[serde(deserialize_with = "deserialize_mac")]
    pub mac: String,
    pub scenario: Scenario,
    pub truncated_follow_up_size: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProfinetConfig {
    pub wire_profile: WireProfile,
    pub link: Link,
    #[serde(deserialize_with = "deserialize_mac")]
    pub test_peer_mac: String,
    pub dcp: DcpConfig,
    pub ptcp_n: PtcpN,
    pub ptcp_f: PtcpF,
}

impl Default for ProfinetConfig {
    fn default() -> Self {
        Self {
            wire_profile: WireProfile::PnetDcpPtcpLabV1,
            link: Link::OwnedDataL2 {},
            test_peer_mac: "02:00:00:00:86:10".into(),
            dcp: DcpConfig {
                mac: "02:00:00:00:86:20".into(),
                initial_station_name: "protocol-target-lab-profinet".into(),
                initial_ip_suite: IpSuite {
                    ip: "198.18.86.20".into(),
                    netmask: "255.255.255.0".into(),
                    gateway: "0.0.0.0".into(),
                },
            },
            ptcp_n: PtcpN {
                mac: "02:00:00:00:86:21".into(),
                scenario: Scenario::Good {},
            },
            ptcp_f: PtcpF {
                mac: "02:00:00:00:86:22".into(),
                scenario: Scenario::Good {},
                truncated_follow_up_size: 37,
            },
        }
    }
}

pub fn station_name(s: &str) -> Result<()> {
    let labels = s.split('.').collect::<Vec<_>>();
    if s.is_empty()
        || s.len() > 240
        || labels.iter().any(|x| {
            x.is_empty()
                || x.len() > 63
                || x.starts_with('-')
                || x.ends_with('-')
                || !x
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
    {
        return Err(Failure::invalid_input(
            "config.dcp.initial_station_name: canonical lowercase DNS labels 1..63, total <= 240 required",
        ));
    }
    if labels.len() == 4 && labels.iter().all(|x| x.bytes().all(|b| b.is_ascii_digit())) {
        return Err(Failure::invalid_input(
            "config.dcp.initial_station_name: four numeric labels forbidden",
        ));
    }
    if let Some(first) = labels.first() {
        let p = first.split('-').collect::<Vec<_>>();
        if p.first() == Some(&"port")
            && ((p.len() == 2 && p[1].len() == 3 && p[1].bytes().all(|b| b.is_ascii_digit()))
                || (p.len() == 3
                    && p[1].len() == 3
                    && p[2].len() == 5
                    && p[1..].iter().all(|x| x.bytes().all(|b| b.is_ascii_digit()))))
        {
            return Err(Failure::invalid_input(
                "config.dcp.initial_station_name: reserved port name",
            ));
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct TestBudget {
    pub checks: u64,
    pub actual_requests: u64,
    pub phase_bounds_ms: Vec<u64>,
    pub total_ms: u64,
    pub restore_reserve_ms: u64,
}

impl ProfinetConfig {
    pub fn validate(&self) -> Result<()> {
        let mut seen = std::collections::HashSet::new();
        for s in [
            &self.test_peer_mac,
            &self.dcp.mac,
            &self.ptcp_n.mac,
            &self.ptcp_f.mac,
        ] {
            if *s != normalized_mac(s)? || !seen.insert(s) {
                return Err(Failure::invalid_input(
                    "config.mac: all four roles must be canonical and distinct",
                ));
            }
        }
        station_name(&self.dcp.initial_station_name)?;
        self.dcp.initial_ip_suite.validate()?;
        if ![
            "good",
            "wrong-seq",
            "bad-tlv",
            "wrong-port",
            "old-seq-first",
        ]
        .contains(&self.ptcp_n.scenario.mode())
        {
            return Err(Failure::invalid_input(
                "config.ptcp_n.scenario: no follow-up faults on N node",
            ));
        }
        if !(16..=45).contains(&self.ptcp_f.truncated_follow_up_size) {
            return Err(Failure::invalid_input(
                "config.ptcp_f.truncated_follow_up_size: integer 16..45 required",
            ));
        }
        Ok(())
    }

    pub fn patch(&self, patch: Value) -> Result<Self> {
        let p = patch
            .as_object()
            .ok_or_else(|| Failure::invalid_input("config.patch: object required"))?;
        if p.is_empty() {
            return Err(Failure::invalid_input("config.patch: empty object"));
        }
        let mut v = serde_json::to_value(self)?;
        let obj = v
            .as_object_mut()
            .context("serializable PROFINET config object")?;
        for (k, x) in p {
            if !obj.contains_key(k) || x.is_null() {
                return Err(Failure::invalid_input(format!(
                    "config.patch: unknown or null field {k}"
                )));
            }
            obj.insert(k.clone(), x.clone());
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

    pub fn test_budget(&self, method: &str) -> Result<TestBudget> {
        self.validate()?;
        if !CASES.contains(&method) {
            return Err(Failure::invalid_input(
                "config.test: select PROFINET case or ALL",
            ));
        }
        let checks = if method == "ALL" {
            24
        } else if method == "DCP_READ" {
            14
        } else if method.starts_with("DCP_WRITE_") {
            1
        } else {
            2
        };
        let requests = if method == "ALL" {
            26
        } else if method == "PTCP_SYNC_FOLLOW_UP" {
            4
        } else {
            checks
        };
        Ok(TestBudget {
            checks,
            actual_requests: requests,
            phase_bounds_ms: vec![
                if method == "DCP_SIGNAL" { 5000 } else { 3000 };
                checks as usize
            ],
            total_ms: CLIENT_BUDGET_MS,
            restore_reserve_ms: if method.starts_with("DCP_WRITE_") {
                30_000
            } else {
                0
            },
        })
    }
}

pub fn config_args(c: &ProfinetConfig) -> Result<Vec<String>> {
    c.validate()?;
    Ok(vec!["--config-json".into(), serde_json::to_string(c)?])
}

pub fn schema() -> Value {
    let scenario = |modes: &[&str]| {
        json!({
            "oneOf": modes.iter().map(|m| json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["mode"],
                "properties": {"mode": {"const": m}}
            })).collect::<Vec<_>>()
        })
    };
    let n = [
        "good",
        "wrong-seq",
        "bad-tlv",
        "wrong-port",
        "old-seq-first",
    ];
    let f = [
        "good",
        "wrong-seq",
        "missing-follow-up",
        "bad-tlv",
        "wrong-port",
        "old-seq-first",
        "truncated-follow-up",
        "follow-up-reserved",
        "follow-up-padding",
        "follow-up-duplicate-port",
        "follow-up-bad-end",
    ];
    let mac = json!({"type": "string", "pattern": "^[0-9a-fA-F]{2}(:[0-9a-fA-F]{2}){5}$"});
    let ptcp_n = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["mac", "scenario"],
        "properties": {
            "mac": mac,
            "scenario": scenario(&n)
        }
    });
    let ptcp_f = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["mac", "scenario", "truncated_follow_up_size"],
        "properties": {
            "mac": mac,
            "scenario": scenario(&f),
            "truncated_follow_up_size": {"type": "integer", "minimum": 16, "maximum": 45}
        }
    });
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["wire_profile", "link", "test_peer_mac", "dcp", "ptcp_n", "ptcp_f"],
        "default": ProfinetConfig::default(),
        "properties": {
            "wire_profile": {"const": "pnet-dcp-ptcp-lab-v1"},
            "link": {
                "type": "object",
                "additionalProperties": false,
                "required": ["mode"],
                "properties": {"mode": {"const": "owned-data-l2"}}
            },
            "test_peer_mac": mac,
            "dcp": {
                "type": "object",
                "additionalProperties": false,
                "required": ["mac", "initial_station_name", "initial_ip_suite"],
                "properties": {
                    "mac": mac,
                    "initial_station_name": {"type": "string", "minLength": 1, "maxLength": 240},
                    "initial_ip_suite": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["ip", "netmask", "gateway"],
                        "properties": {
                            "ip": {"type": "string", "format": "ipv4"},
                            "netmask": {"type": "string", "format": "ipv4"},
                            "gateway": {"type": "string", "format": "ipv4"}
                        }
                    }
                }
            },
            "ptcp_n": ptcp_n,
            "ptcp_f": ptcp_f
        },
        "notes": [
            "Three simultaneous actual data MAC identities; native p-net DCP and autonomous software PTCP N/F",
            "initial_* apply only to a new persistent native store, existing native values take priority",
            "Read-only ALL runs 24 checks / 26 transmitted request frames; Sync/Announce have no wire ACK",
            "No cyclic IO, IRT, hardware precision, GPIO or PI certification claim"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_runtime_capabilities_are_required() {
        let mut labels = serde_json::Map::new();
        for kind in IMAGE_SCHEMAS {
            labels.insert(
                format!("io.protocol-target-lab.profinet-{kind}-schema"),
                json!("1"),
            );
        }
        labels.insert(
            "io.protocol-target-lab.profinet-native-abi".into(),
            json!(NATIVE_ABI),
        );
        let labels = Value::Object(labels);
        assert!(image_schemas_match(&labels));
        for kind in IMAGE_SCHEMAS {
            let key = format!("io.protocol-target-lab.profinet-{kind}-schema");
            let mut missing = labels.clone();
            missing.as_object_mut().unwrap().remove(&key);
            assert!(!image_schemas_match(&missing), "missing {kind}");
        }
        let mut bad_abi = labels.clone();
        bad_abi["io.protocol-target-lab.profinet-native-abi"] = json!("wrong");
        assert!(!image_schemas_match(&bad_abi));
    }

    #[test]
    fn defaults_and_strict_validation() {
        let c = ProfinetConfig::default();
        c.validate().unwrap();
        assert_eq!(c.test_budget("ALL").unwrap().checks, 24);
        assert_eq!(c.test_budget("ALL").unwrap().actual_requests, 26);
        assert_eq!(
            c.test_budget("PTCP_SYNC_FOLLOW_UP")
                .unwrap()
                .actual_requests,
            4
        );
        for p in [
            json!({"dcp": {}}),
            json!({"ptcp_n": {"mac": c.ptcp_n.mac, "scenario": {"mode": "missing-follow-up"}}}),
            json!({"test_peer_mac": c.dcp.mac}),
            json!({"wire_profile": null}),
            json!({"link": {"mode": "host-interface"}}),
            json!({"ptcp_f": {"mac": c.ptcp_f.mac, "scenario": {"mode": "good"}, "truncated_follow_up_size": 15}}),
            json!({"ptcp_f": {"mac": c.ptcp_f.mac, "scenario": {"mode": "good"}, "truncated_follow_up_size": 46}}),
        ] {
            assert!(c.patch(p.clone()).is_err(), "{p}");
        }
        for n in [
            "",
            "ABC",
            "a..b",
            "-a",
            "a-",
            "1.2.3.4",
            "port-001",
            "port-001-00001",
        ] {
            assert!(station_name(n).is_err(), "{n}");
        }
    }

    #[test]
    fn ip_boundaries() {
        for (i, m, g) in [
            ("0.0.0.0", "0.0.0.0", "0.0.0.0"),
            ("198.18.1.2", "255.255.255.0", "0.0.0.0"),
            ("198.18.1.2", "255.255.255.0", "198.18.1.1"),
        ] {
            IpSuite {
                ip: i.into(),
                netmask: m.into(),
                gateway: g.into(),
            }
            .validate()
            .unwrap();
        }
        for (i, m, g) in [
            ("198.18.1.2", "255.255.255.255", "198.18.1.2"),
            ("198.18.1.2", "255.255.255.254", "0.0.0.0"),
            ("198.18.1.0", "255.255.255.0", "0.0.0.0"),
            ("198.18.1.2", "255.0.255.0", "0.0.0.0"),
            ("198.18.1.2", "255.255.255.0", "198.18.2.1"),
            ("127.0.0.1", "255.255.255.0", "0.0.0.0"),
        ] {
            assert!(
                IpSuite {
                    ip: i.into(),
                    netmask: m.into(),
                    gateway: g.into(),
                }
                .validate()
                .is_err(),
                "{i}/{m}/{g}"
            );
        }
    }
}
