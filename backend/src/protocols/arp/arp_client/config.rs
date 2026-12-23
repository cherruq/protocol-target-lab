use crate::{
    framework::Failure,
    shared::l2::{normalized_mac, role_ipv4, validate_interface_name},
};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const OBSERVER_PORT: u16 = 18086;
pub const PATH: &str = "peer";
pub const CASES: [&str; 5] = [
    "OBSERVE_REQUEST",
    "MAPPING",
    "REJECT_REPLY",
    "TIMEOUT",
    "ALL",
];
pub const RUNTIME_LABEL: &str = "io.protocol-target-lab.arp-client-runtime-id";
pub const NETWORK_KIND: &str = "arp-client-l2";
pub const FILTER_HASH: &str = "4c5aa70c5e4491d80464cc65f5a5bbc5a041c913542e6e541f54b4c5b08be132";
pub const FILTER: [[u32; 4]; 5] = [
    [40, 0, 0, 12],
    [21, 2, 0, 2054],
    [21, 1, 0, 32821],
    [6, 0, 0, 0],
    [6, 0, 0, 4294967295],
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum WireProfile {
    #[serde(rename = "ethernet-ipv4-active-arp")]
    EthernetIpv4,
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

    pub fn interface(&self) -> &str {
        match self {
            Self::DockerBridge {} => "eth0",
            Self::HostInterface { interface } => interface,
        }
    }

    pub fn is_bridge(&self) -> bool {
        matches!(self, Self::DockerBridge {})
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Whois,
    ResponseFuzz,
    Rarp,
    Inarp,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Whois => "whois",
            Self::ResponseFuzz => "response-fuzz",
            Self::Rarp => "rarp",
            Self::Inarp => "inarp",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Scenario {
    Normal {},
    WrongTargetIp {},
    WrongTargetMac {},
    UnknownTha {},
    ShortArp {},
    NonzeroRarpProto {},
    NonzeroWhoisTha {},
}

impl Scenario {
    pub fn mode(&self) -> &'static str {
        match self {
            Self::Normal {} => "normal",
            Self::WrongTargetIp {} => "wrong-target-ip",
            Self::WrongTargetMac {} => "wrong-target-mac",
            Self::UnknownTha {} => "unknown-tha",
            Self::ShortArp {} => "short-arp",
            Self::NonzeroRarpProto {} => "nonzero-rarp-proto",
            Self::NonzeroWhoisTha {} => "nonzero-whois-tha",
        }
    }

    pub fn positive(&self) -> bool {
        matches!(
            self,
            Self::Normal {} | Self::NonzeroRarpProto {} | Self::NonzeroWhoisTha {}
        )
    }

    pub fn valid_for(&self, mode: Mode) -> bool {
        match self {
            Self::Normal {} | Self::ShortArp {} => true,
            Self::WrongTargetIp {} | Self::NonzeroWhoisTha {} => {
                matches!(mode, Mode::Whois | Mode::ResponseFuzz)
            }
            Self::UnknownTha {} | Self::NonzeroRarpProto {} => mode == Mode::Rarp,
            Self::WrongTargetMac {} => mode == Mode::Inarp,
        }
    }
}

pub(super) fn deserialize_mac<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<String, D::Error> {
    normalized_mac(&String::deserialize(d)?).map_err(serde::de::Error::custom)
}

pub(super) fn deserialize_optional_mac<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)?
        .as_deref()
        .map(normalized_mac)
        .transpose()
        .map_err(serde::de::Error::custom)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ArpClientConfig {
    pub wire_profile: WireProfile,
    pub link: Link,
    #[serde(deserialize_with = "deserialize_mac")]
    pub source_mac: String,
    pub source_ip: String,
    #[serde(deserialize_with = "deserialize_optional_mac")]
    pub server_mac: Option<String>,
    pub server_ip: String,
    pub assigned_ip: String,
    pub mode: Mode,
    pub request_scenario: Scenario,
    pub interval_ms: u32,
    pub timeout_ms: u32,
    pub retries: u8,
}

impl Default for ArpClientConfig {
    fn default() -> Self {
        Self {
            wire_profile: WireProfile::EthernetIpv4,
            link: Link::DockerBridge {},
            source_mac: "02:00:00:00:01:10".into(),
            source_ip: "198.18.1.10".into(),
            server_mac: Some("02:00:00:00:01:20".into()),
            server_ip: "198.18.1.20".into(),
            assigned_ip: "198.18.1.10".into(),
            mode: Mode::Whois,
            request_scenario: Scenario::Normal {},
            interval_ms: 500,
            timeout_ms: 1000,
            retries: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct TestBudget {
    pub phase_bounds_ms: Vec<u64>,
    pub total_ms: u64,
    pub positive: bool,
}

impl ArpClientConfig {
    pub fn validate(&self) -> Result<()> {
        let source = role_ipv4(&self.source_ip)?;
        let server = role_ipv4(&self.server_ip)?;
        role_ipv4(&self.assigned_ip)?;
        if source == server {
            return Err(Failure::invalid_input(
                "config.roles: source_ip must differ from server_ip",
            ));
        }
        if self.source_mac != normalized_mac(&self.source_mac)? {
            return Err(Failure::invalid_input(
                "config.source_mac: canonical MAC required",
            ));
        }
        if let Some(peer) = &self.server_mac {
            if *peer != normalized_mac(peer)? || self.source_mac == *peer {
                return Err(Failure::invalid_input(
                    "config.server_mac: canonical MAC distinct from source_mac required",
                ));
            }
        } else if self.mode != Mode::Whois || self.request_scenario != (Scenario::Normal {}) {
            return Err(Failure::invalid_input(
                "config.server_mac: peer MAC required outside normal WHOIS",
            ));
        }
        validate_interface_name(self.link.interface())?;
        if !(10..=60000).contains(&self.interval_ms)
            || !(10..=60000).contains(&self.timeout_ms)
            || self.retries > 10
        {
            return Err(Failure::invalid_input(
                "config.timers: interval_ms/timeout_ms 10..60000, retries 0..10 required",
            ));
        }
        if !self.request_scenario.valid_for(self.mode) {
            return Err(Failure::invalid_input(format!(
                "config.request_scenario: {} is not supported by {}",
                self.request_scenario.mode(),
                self.mode.name()
            )));
        }
        Ok(())
    }

    pub fn peer_mac(&self) -> Result<&str> {
        self.server_mac.as_deref().ok_or_else(|| {
            Failure::invalid_input(
                "config.server_mac: this operation requires an explicit peer MAC",
            )
        })
    }

    pub fn validate_for_verification(&self) -> Result<()> {
        self.peer_mac()?;
        self.validate()
    }

    pub fn observer_hash(&self) -> Result<String> {
        let value = serde_json::to_value(self).context("serializable ARP config")?;
        let bytes = serde_json::to_vec(&value).context("serializable ARP config")?;
        Ok(format!("{:x}", Sha256::digest(bytes)))
    }

    pub fn fingerprint(&self) -> Result<String> {
        let bytes = serde_json::to_vec(self).context("serializable ARP config")?;
        Ok(format!("{:x}", Sha256::digest(bytes)))
    }

    pub fn test_budget(&self, method: &str) -> Result<TestBudget> {
        self.validate_for_verification()?;
        if !CASES.contains(&method) {
            return Err(Failure::invalid_input(
                "config.test: choose OBSERVE_REQUEST/MAPPING/REJECT_REPLY/TIMEOUT or ALL",
            ));
        }
        let positive = self.request_scenario.positive();
        let w = u64::from(self.interval_ms) + u64::from(self.timeout_ms);
        let timeout = u64::from(self.timeout_ms);
        let one = |m: &str| match m {
            "OBSERVE_REQUEST" => w + 1000,
            "MAPPING" => w + 1000 + if positive { 0 } else { timeout },
            "REJECT_REPLY" => w + 1000 + if positive { 100 } else { timeout },
            "TIMEOUT" => w + timeout + 1000,
            _ => w + timeout + 1000,
        };
        let phase_bounds_ms = if method == "ALL" {
            CASES[..4].iter().map(|m| one(m)).collect::<Vec<_>>()
        } else {
            vec![one(method)]
        };
        let total_ms = 4000 + 2 * phase_bounds_ms.iter().sum::<u64>();
        if self.timeout_ms < 250 || phase_bounds_ms.iter().any(|n| *n > 4000) || total_ms > 30000 {
            return Err(Failure::invalid_input(
                "config.test: legal runtime timers cannot fit selected bounded test (timeout>=250ms, phase<=4000ms, total<=30000ms required)",
            ));
        }
        Ok(TestBudget {
            phase_bounds_ms,
            total_ms,
            positive,
        })
    }

    pub fn role_addresses(&self) -> Result<Vec<std::net::Ipv4Addr>> {
        let mut ips = vec![
            role_ipv4(&self.source_ip)?,
            role_ipv4(&self.server_ip)?,
            role_ipv4(&self.assigned_ip)?,
        ];
        if matches!(self.request_scenario, Scenario::WrongTargetIp {}) {
            let mut octets = role_ipv4(&self.server_ip)?.octets();
            octets[3] ^= 1;
            ips.push(octets.into());
        }
        if matches!(self.request_scenario, Scenario::NonzeroRarpProto {}) {
            ips.push(std::net::Ipv4Addr::new(5, 6, 7, 8));
        }
        Ok(ips)
    }
}

pub fn schema() -> Value {
    let scenarios = [
        "normal",
        "wrong-target-ip",
        "wrong-target-mac",
        "unknown-tha",
        "short-arp",
        "nonzero-rarp-proto",
        "nonzero-whois-tha",
    ]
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
        "limits": super::request::limits(),
        "default": super::request::Form::default(),
        "required": [
            "link",
            "source_mac",
            "source_ip",
            "server_mac",
            "server_ip",
            "assigned_ip",
            "mode",
            "request_scenario",
            "timeout_ms",
            "count",
            "interval_ms"
        ],
        "properties": {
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
                            "interface": {"type": "string", "pattern": "^[A-Za-z0-9_][A-Za-z0-9_.-]{0,14}$"}
                        }
                    }
                ]
            },
            "source_mac": {"type": "string"},
            "source_ip": {"type": ["string", "null"], "format": "ipv4"},
            "server_mac": {"type": ["string", "null"]},
            "server_ip": {"type": "string", "format": "ipv4"},
            "assigned_ip": {"type": ["string", "null"], "format": "ipv4"},
            "mode": {"type": "string", "enum": ["whois", "response-fuzz", "rarp", "inarp"]},
            "request_scenario": {"oneOf": scenarios},
            "timeout_ms": {"type": "integer", "minimum": super::request::MIN_TIMEOUT_MS, "maximum": super::request::MAX_TIMEOUT_MS},
            "count": {"type": "integer", "minimum": 1, "maximum": super::request::MAX_COUNT},
            "interval_ms": {"type": "integer", "minimum": 0, "maximum": super::request::MAX_INTERVAL_MS}
        },
        "notes": [
            "Finite active Ethernet/IPv4 requester; optional inverse responder verification uses a temporary peer container",
            "Role IPs do not assign OS addresses; no application UDP/TCP bind port",
            "Fifteen valid mode/scenario pairs; wrong combinations are rejected atomically",
            "Normal WHOIS may omit server_mac (null) to discover the first matching reply MAC",
            "No wire transaction ID or ACK; late identical replies remain ambiguous",
            "Default owned internal Docker bridge provides software L2; host-interface uses an existing Ethernet NIC/MAC"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply_pair(c: &ArpClientConfig, mode: &str, scenario: &str) -> Result<ArpClientConfig> {
        let mut v = serde_json::to_value(c)?;
        v["mode"] = json!(mode);
        v["request_scenario"] = json!({"mode": scenario});
        let next: ArpClientConfig = serde_json::from_value(v)?;
        next.validate_for_verification()?;
        Ok(next)
    }

    #[test]
    fn valid_combinations_and_bounds_are_atomic() {
        let c = ArpClientConfig::default();
        c.validate().unwrap();
        let modes = ["whois", "response-fuzz", "rarp", "inarp"];
        let scenarios = [
            "normal",
            "wrong-target-ip",
            "wrong-target-mac",
            "unknown-tha",
            "short-arp",
            "nonzero-rarp-proto",
            "nonzero-whois-tha",
        ];
        let mut valid = 0;
        for mode in modes {
            for scenario in scenarios {
                if let Ok(n) = apply_pair(&c, mode, scenario) {
                    valid += 1;
                    n.validate().unwrap();
                }
            }
        }
        assert_eq!(valid, 15);
        assert!(apply_pair(&c, "inarp", "nonzero-whois-tha").is_err());
    }

    #[test]
    fn experiment_role_collision_set_includes_actual_mutated_wire_targets() {
        let c = ArpClientConfig::default();
        let wrong = apply_pair(&c, "whois", "wrong-target-ip").unwrap();
        assert!(
            wrong
                .role_addresses()
                .unwrap()
                .contains(&std::net::Ipv4Addr::new(198, 18, 1, 21))
        );
        let r = apply_pair(&c, "rarp", "nonzero-rarp-proto").unwrap();
        assert!(
            r.role_addresses()
                .unwrap()
                .contains(&std::net::Ipv4Addr::new(5, 6, 7, 8))
        );
    }

    #[test]
    fn legal_runtime_and_selected_testability_are_distinct() {
        let c = ArpClientConfig::default();
        assert_eq!(c.test_budget("ALL").unwrap().total_ms, 26200);
        let mut n = apply_pair(&c, "whois", "short-arp").unwrap();
        assert_eq!(n.test_budget("ALL").unwrap().total_ms, 30000);
        assert_eq!(n.test_budget("TIMEOUT").unwrap().total_ms, 11000);
        n.retries = 10;
        assert_eq!(n.test_budget("ALL").unwrap().total_ms, 30000);
        let mut large = n.clone();
        large.timeout_ms = 1100;
        assert!(large.test_budget("ALL").is_err());
        assert!(large.test_budget("TIMEOUT").is_ok());
        let mut short_timeout = c.clone();
        short_timeout.timeout_ms = 10;
        assert!(short_timeout.test_budget("ALL").is_err());
    }
}
