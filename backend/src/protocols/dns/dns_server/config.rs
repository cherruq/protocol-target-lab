use crate::framework::Failure;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    net::{Ipv4Addr, Ipv6Addr},
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub name: String,
    pub record_type: String,
    pub value: String,
    pub ttl: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct DnsConfig {
    pub bind_ip: String,
    pub port: u16,
    pub udp_enabled: bool,
    pub tcp_enabled: bool,
    pub records: Vec<Record>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub tls_enabled: bool,
    #[serde(
        default = "default_tls_port",
        skip_serializing_if = "is_default_tls_port"
    )]
    pub tls_port: u16,
    #[serde(default = "default_profile", skip_serializing_if = "is_standard")]
    pub response_profile: String,
    #[serde(default = "default_fixture_set", skip_serializing_if = "is_final")]
    pub fixture_set: String,
}

#[derive(Clone, Copy, Debug)]
pub struct Endpoint {
    pub role: &'static str,
    pub ip: Ipv4Addr,
    pub port: u16,
    pub transport: &'static str,
}

fn is_false(v: &bool) -> bool {
    !*v
}
fn default_tls_port() -> u16 {
    1853
}
fn is_default_tls_port(v: &u16) -> bool {
    *v == 1853
}
fn default_profile() -> String {
    "standard".into()
}
fn is_standard(v: &String) -> bool {
    v == "standard"
}
fn default_fixture_set() -> String {
    "final".into()
}
fn is_final(v: &String) -> bool {
    v == "final"
}

pub fn fixture_paths(config: &DnsConfig) -> Vec<String> {
    let catalog: Value = serde_json::from_str(include_str!(
        "../../../../../protocols/dns/dns_server/worker/fixtures/catalog.json"
    ))
    .expect("bundled fixture catalog");
    catalog["scenarios"]
        .as_array()
        .expect("fixture list")
        .iter()
        .filter(|f| f["fixture_set"] == config.fixture_set)
        .filter(|f| match f["transport"].as_str() {
            Some("UDP") => config.udp_enabled,
            _ => config.tcp_enabled || config.tls_enabled,
        })
        .map(|f| f["id"].as_str().expect("fixture id").to_owned())
        .collect()
}

pub fn canonical_name(name: &str) -> String {
    name.trim_end_matches('.').to_ascii_lowercase()
}

impl Default for DnsConfig {
    fn default() -> Self {
        Self {
            bind_ip: "0.0.0.0".into(),
            port: 15353,
            udp_enabled: true,
            tcp_enabled: true,
            tls_enabled: false,
            tls_port: default_tls_port(),
            response_profile: default_profile(),
            fixture_set: default_fixture_set(),
            records: vec![Record {
                name: "device.test".into(),
                record_type: "A".into(),
                value: "192.0.2.28".into(),
                ttl: 60,
            }],
        }
    }
}

impl DnsConfig {
    pub fn patch(&self, value: Value) -> Result<Self> {
        serde_json::from_value::<DnsConfigPatch>(value)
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
        if self.tls_port == 0
            || (self.tls_enabled && self.tcp_enabled && self.port == self.tls_port)
        {
            return Err(Failure::invalid_input(
                "config.tls_port: expected 1..65535, distinct from enabled TCP port",
            ));
        }
        if !["standard", "legacy-fixtures"].contains(&self.response_profile.as_str())
            || !["final", "short", "wrong-id"].contains(&self.fixture_set.as_str())
        {
            return Err(Failure::invalid_input(
                "config.response_profile/config.fixture_set: unsupported profile or fixture set",
            ));
        }
        if self.response_profile == "legacy-fixtures"
            && self.fixture_set != "final"
            && (!self.udp_enabled || self.tcp_enabled || self.tls_enabled)
        {
            return Err(Failure::invalid_input(
                "config.fixture_set: short/wrong-id support UDP only",
            ));
        }
        if !self.udp_enabled && !self.tcp_enabled && !self.tls_enabled {
            return Err(Failure::invalid_input(
                "config.transports: enable UDP, TCP or TLS",
            ));
        }
        if self.records.is_empty() || self.records.len() > 32 {
            return Err(Failure::invalid_input(
                "config.records: expected 1..32 records",
            ));
        }
        let mut unique = HashSet::new();
        let mut sets = HashMap::new();
        for record in &self.records {
            let name = canonical_name(&record.name);
            if record.name.ends_with("..")
                || name.is_empty()
                || name.len() > 253
                || !name.split('.').all(|label| {
                    !label.is_empty()
                        && label.len() <= 63
                        && label.as_bytes()[0].is_ascii_alphanumeric()
                        && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
                        && label
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
            {
                return Err(Failure::invalid_input(
                    "config.records.name: expected ASCII DNS hostname (labels 1..63, total <=253)",
                ));
            }
            let value = match record.record_type.as_str() {
                "A" => record
                    .value
                    .parse::<Ipv4Addr>()
                    .map_err(|_| {
                        Failure::invalid_input("config.records.value: expected IPv4 address")
                    })?
                    .to_string(),
                "AAAA" => record
                    .value
                    .parse::<Ipv6Addr>()
                    .map_err(|_| {
                        Failure::invalid_input("config.records.value: expected IPv6 address")
                    })?
                    .to_string(),
                _ => {
                    return Err(Failure::invalid_input(
                        "config.records.record_type: expected A or AAAA",
                    ));
                }
            };
            if record.ttl > 86400 {
                return Err(Failure::invalid_input(
                    "config.records.ttl: expected 0..86400",
                ));
            }
            if !unique.insert((name.clone(), record.record_type.clone(), value)) {
                return Err(Failure::invalid_input(
                    "config.records: duplicate name/type/address",
                ));
            }
            let (ttl, count) = sets
                .entry((name, &record.record_type))
                .or_insert((record.ttl, 0));
            *count += 1;
            if *ttl != record.ttl || *count > 16 {
                return Err(Failure::invalid_input(
                    "config.records: each RRset needs a consistent TTL and at most 16 addresses",
                ));
            }
        }
        Ok(())
    }

    pub fn transports(&self) -> Vec<&'static str> {
        [
            (self.udp_enabled, "UDP"),
            (self.tcp_enabled, "TCP"),
            (self.tls_enabled, "TLS"),
        ]
        .into_iter()
        .filter_map(|(on, name)| on.then_some(name))
        .collect()
    }

    pub fn names(&self) -> Vec<String> {
        self.records
            .iter()
            .map(|r| canonical_name(&r.name))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub fn endpoints(&self) -> Result<Vec<Endpoint>> {
        let ip: Ipv4Addr = self
            .bind_ip
            .parse()
            .map_err(|_| Failure::invalid_input("config.bind_ip: expected IPv4 address"))?;
        let mut endpoints = Vec::new();
        if self.udp_enabled {
            endpoints.push(Endpoint {
                role: "port",
                ip,
                port: self.port,
                transport: "UDP",
            });
        }
        if self.tcp_enabled {
            endpoints.push(Endpoint {
                role: "port",
                ip,
                port: self.port,
                transport: "TCP",
            });
        }
        if self.tls_enabled {
            endpoints.push(Endpoint {
                role: "tls_port",
                ip,
                port: self.tls_port,
                transport: "TCP",
            });
        }
        Ok(endpoints)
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
pub struct DnsConfigPatch {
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
    pub udp_enabled: Option<bool>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub tcp_enabled: Option<bool>,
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
    pub response_profile: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub fixture_set: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub records: Option<Vec<Record>>,
}

impl DnsConfigPatch {
    pub fn apply(self, mut config: DnsConfig) -> Result<DnsConfig> {
        if self.bind_ip.is_none()
            && self.port.is_none()
            && self.udp_enabled.is_none()
            && self.tcp_enabled.is_none()
            && self.tls_enabled.is_none()
            && self.tls_port.is_none()
            && self.response_profile.is_none()
            && self.fixture_set.is_none()
            && self.records.is_none()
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
        if let Some(udp_enabled) = self.udp_enabled {
            config.udp_enabled = udp_enabled;
        }
        if let Some(tcp_enabled) = self.tcp_enabled {
            config.tcp_enabled = tcp_enabled;
        }
        if let Some(tls_enabled) = self.tls_enabled {
            config.tls_enabled = tls_enabled;
        }
        if let Some(tls_port) = self.tls_port {
            config.tls_port = tls_port;
        }
        if let Some(response_profile) = self.response_profile {
            config.response_profile = response_profile;
        }
        if let Some(fixture_set) = self.fixture_set {
            config.fixture_set = fixture_set;
        }
        if let Some(records) = self.records {
            config.records = records;
        }
        config.validate()?;
        Ok(config)
    }
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "implementation": "dnsmasq 2.90",
        "supported_transports": ["UDP", "TCP", "TLS"],
        "default": DnsConfig::default(),
        "properties": {
            "bind_ip": {"type": "string", "format": "ipv4", "default": "0.0.0.0"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535, "default": 15353},
            "udp_enabled": {"type": "boolean", "default": true},
            "tcp_enabled": {"type": "boolean", "default": true},
            "tls_enabled": {"type": "boolean", "default": false},
            "tls_port": {"type": "integer", "minimum": 1, "maximum": 65535, "default": 1853},
            "response_profile": {"enum": ["standard", "legacy-fixtures"], "default": "standard"},
            "fixture_set": {"enum": ["final", "short", "wrong-id"], "default": "final"},
            "records": {
                "type": "array",
                "minItems": 1,
                "maxItems": 32,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "name": {"type": "string", "maxLength": 254},
                        "record_type": {"enum": ["A", "AAAA"]},
                        "value": {"type": "string"},
                        "ttl": {"type": "integer", "minimum": 0, "maximum": 86400}
                    },
                    "required": ["name", "record_type", "value", "ttl"]
                }
            }
        },
        "required": ["bind_ip", "port", "udp_enabled", "tcp_enabled", "records"],
        "constraints": [
            "Enable at least one transport",
            "ASCII DNS hostname labels <=63; canonical name <=253",
            "Each name/type RRset has <=16 addresses and consistent TTL",
            "No duplicate name/type/address",
            "Unknown names are negative; no public recursion"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;

    #[test]
    fn config_rejects_invalid_rrsets_and_transport_shapes() {
        let base = DnsConfig::default();
        assert!(base.validate().is_ok());
        let mut c = base.clone();
        c.udp_enabled = false;
        c.tcp_enabled = false;
        assert!(c.validate().is_err());
        c.tls_enabled = true;
        assert!(c.validate().is_ok());

        for name in [
            "",
            "bad..test",
            "-bad.test",
            "bad_.test",
            "device.test..",
            "é.test",
        ] {
            let mut c = base.clone();
            c.records[0].name = name.into();
            assert!(c.validate().is_err(), "{name}");
        }
        let mut c = base.clone();
        c.records[0].name = "DEVICE.test.".into();
        assert!(c.validate().is_ok());
        c.records.push(base.records[0].clone());
        assert!(c.validate().is_err());
        c.records[1].value = "192.0.2.29".into();
        c.records[1].ttl = 61;
        assert!(c.validate().is_err());
        c.records[1].ttl = 60;
        assert!(c.validate().is_ok());
        c.records[1].record_type = "AAAA".into();
        c.records[1].value = "2001:db8::1".into();
        assert!(c.validate().is_ok());
        c.records[1].ttl = 86401;
        assert!(c.validate().is_err());
        let mut c = base.clone();
        c.records = (1..=17)
            .map(|n| Record {
                value: format!("192.0.2.{n}"),
                ..base.records[0].clone()
            })
            .collect();
        assert!(c.validate().is_err());
    }

    #[test]
    fn default_json_omits_default_extensions_and_patches_are_atomic() {
        let base = ProtocolConfig::from(DnsConfig::default());
        let raw = serde_json::to_value(&base).unwrap();
        assert_eq!(raw.as_object().unwrap().len(), 5);

        let patched = base
            .patch(json!({"port": 15453, "udp_enabled": false}))
            .unwrap();
        let ProtocolConfig::Dns(c) = patched else {
            panic!("DNS variant lost");
        };
        assert_eq!(c.port, 15453);
        assert!(!c.udp_enabled);
        assert!(c.tcp_enabled);
        assert_eq!(c.records, DnsConfig::default().records);

        for invalid in [
            json!({}),
            json!({"records": null}),
            json!({"tls_enabled": null}),
            json!({"unknown_field": 4}),
            json!({"udp_enabled": false, "tcp_enabled": false}),
            json!({"tls_enabled": true, "tls_port": 15353}),
            json!({"response_profile": "legacy-fixtures", "fixture_set": "short"}),
        ] {
            assert!(base.patch(invalid.clone()).is_err(), "{invalid}");
        }

        let tls_port_only = base.patch(json!({"tls_port": 18530})).unwrap();
        assert!(matches!(tls_port_only, ProtocolConfig::Dns(c) if c.tls_port == 18530));

        let udp_and_tls_same_port = base
            .patch(json!({"tcp_enabled": false, "tls_enabled": true, "tls_port": 15353}))
            .unwrap();
        assert!(
            matches!(udp_and_tls_same_port, ProtocolConfig::Dns(c) if c.endpoints().unwrap().len() == 2)
        );
    }

    #[test]
    fn fixture_paths_cover_all_57_scenarios_by_set_and_transport() {
        let mut final_all = DnsConfig {
            tls_enabled: true,
            response_profile: "legacy-fixtures".into(),
            fixture_set: "final".into(),
            ..DnsConfig::default()
        };
        assert_eq!(fixture_paths(&final_all).len(), 55);
        final_all.udp_enabled = false;
        assert_eq!(fixture_paths(&final_all).len(), 20);
        let short = DnsConfig {
            tcp_enabled: false,
            response_profile: "legacy-fixtures".into(),
            fixture_set: "short".into(),
            ..DnsConfig::default()
        };
        assert_eq!(fixture_paths(&short), vec!["short/short"]);
        let wrong_id = DnsConfig {
            fixture_set: "wrong-id".into(),
            ..short
        };
        assert_eq!(fixture_paths(&wrong_id), vec!["wrong-id/wrong-id"]);
    }
}
