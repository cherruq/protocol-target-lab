//! RFC 2131 / RFC 2132 DHCPv4 Server configuration backed by upstream dnsmasq 2.90.
use crate::{framework::Failure, shared::l2::normalized_mac};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::net::Ipv4Addr;

pub const OBSERVER_PORT: u16 = 18091;
pub const PATH: &str = "dhcp";
pub const RUNTIME_LABEL: &str = "io.protocol-target-lab.dhcp-runtime-id";
pub const NETWORK_KIND: &str = "dhcp-data";
pub const DNSMASQ_VERSION: &str = "2.90";
pub const MIN_LEASE_SECONDS: u32 = 120;
pub const MAX_LEASE_SECONDS: u32 = 86400;
pub const MAX_POOL_SIZE: u32 = 200;
pub const CASES: [&str; 4] = ["DORA_LEASE", "RENEW_NAK", "MALFORMED_RESILIENCE", "ALL"];
pub const IMAGE_SCHEMAS: [&str; 3] = ["response", "client", "observer"];
pub const EXECUTION_BUDGET_SECS: u64 = 60;
pub const CLEANUP_BUDGET_SECS: u64 = 10;

pub fn image_schemas_match(labels: &Value) -> bool {
    IMAGE_SCHEMAS
        .iter()
        .all(|s| labels[format!("io.protocol-target-lab.dhcp-{s}-schema")] == "1")
        && labels["io.protocol-target-lab.dnsmasq-version"] == DNSMASQ_VERSION
}

fn deserialize_mac<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<String, D::Error> {
    normalized_mac(&String::deserialize(d)?).map_err(serde::de::Error::custom)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DhcpConfig {
    pub subnet_cidr: String,
    pub server_ip: String,
    pub pool_start: String,
    pub pool_end: String,
    pub lease_seconds: u32,
    pub router_ip: String,
    pub dns_server_ip: String,
    pub domain_name: String,
    pub authoritative: bool,
    #[serde(deserialize_with = "deserialize_mac")]
    pub test_peer_mac: String,
}

impl Default for DhcpConfig {
    fn default() -> Self {
        Self {
            subnet_cidr: "10.240.67.0/24".into(),
            server_ip: "10.240.67.2".into(),
            pool_start: "10.240.67.50".into(),
            pool_end: "10.240.67.150".into(),
            lease_seconds: 300,
            router_ip: "10.240.67.1".into(),
            dns_server_ip: "10.240.67.2".into(),
            domain_name: "dhcp.protocol-target-lab.test".into(),
            authoritative: true,
            test_peer_mac: "02:42:ac:11:67:01".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParsedSubnet {
    pub network: u32,
    pub prefix: u8,
    pub mask: u32,
    pub broadcast: u32,
    pub gateway: u32,
}

impl ParsedSubnet {
    pub fn gateway_ip(self) -> Ipv4Addr {
        Ipv4Addr::from(self.gateway)
    }

    pub fn netmask_ip(self) -> Ipv4Addr {
        Ipv4Addr::from(self.mask)
    }
}

pub fn prefix_to_mask(prefix: u8) -> u32 {
    if prefix == 0 {
        0
    } else {
        !0u32 << (32 - prefix)
    }
}

pub fn cidrs_overlap(net_a: u32, prefix_a: u8, net_b: u32, prefix_b: u8) -> bool {
    let common_mask = prefix_to_mask(prefix_a.min(prefix_b));
    (net_a & common_mask) == (net_b & common_mask)
}

pub fn parse_ipv4_cidr_loose(value: &str) -> Option<(u32, u8)> {
    let (ip_str, prefix_str) = match value.split_once('/') {
        Some((ip, p)) => (ip, p),
        None => (value, "32"),
    };
    let ip: Ipv4Addr = ip_str.parse().ok()?;
    let prefix: u8 = prefix_str.parse().ok()?;
    if prefix > 32 {
        return None;
    }
    let mask = prefix_to_mask(prefix);
    Some((u32::from(ip) & mask, prefix))
}

fn is_rfc1918_network(network: u32, prefix: u8) -> bool {
    let rfc1918: [(u32, u8); 3] = [
        (u32::from(Ipv4Addr::new(10, 0, 0, 0)), 8),
        (u32::from(Ipv4Addr::new(172, 16, 0, 0)), 12),
        (u32::from(Ipv4Addr::new(192, 168, 0, 0)), 16),
    ];
    rfc1918.iter().any(|&(base, base_prefix)| {
        prefix >= base_prefix && (network & prefix_to_mask(base_prefix)) == base
    })
}

pub fn parse_canonical_ipv4(value: &str, field: &str) -> Result<Ipv4Addr> {
    let addr: Ipv4Addr = value
        .parse()
        .map_err(|_| Failure::invalid_input(format!("{field}: invalid IPv4 address {value:?}")))?;
    if addr.to_string() != value {
        return Err(Failure::invalid_input(format!(
            "{field}: canonical IPv4 format required ({addr})"
        )));
    }
    Ok(addr)
}

pub fn validate_unicast_ipv4(value: &str, field: &str) -> Result<Ipv4Addr> {
    let addr = parse_canonical_ipv4(value, field)?;
    let raw = u32::from(addr);
    let is_reserved = (raw & 0xF000_0000) == 0xF000_0000;
    if addr.is_unspecified()
        || addr.is_loopback()
        || addr.is_multicast()
        || addr.is_link_local()
        || addr.is_broadcast()
        || is_reserved
    {
        return Err(Failure::invalid_input(format!(
            "{field}: unicast IPv4 address required, got {value:?}"
        )));
    }
    Ok(addr)
}

pub fn parse_subnet_cidr(value: &str) -> Result<ParsedSubnet> {
    let Some((ip_str, prefix_str)) = value.split_once('/') else {
        return Err(Failure::invalid_input(
            "config.subnet_cidr: canonical RFC 1918 IPv4 /24../28 CIDR required",
        ));
    };
    let ip = parse_canonical_ipv4(ip_str, "config.subnet_cidr")?;
    let prefix: u8 = prefix_str.parse().map_err(|_| {
        Failure::invalid_input("config.subnet_cidr: integer prefix 24..28 required")
    })?;
    if !(24..=28).contains(&prefix) {
        return Err(Failure::invalid_input(
            "config.subnet_cidr: prefix length must be between /24 and /28",
        ));
    }
    let mask = prefix_to_mask(prefix);
    let raw = u32::from(ip);
    if (raw & !mask) != 0 {
        return Err(Failure::invalid_input(
            "config.subnet_cidr: host bits must be zero",
        ));
    }
    if format!("{ip}/{prefix}") != value {
        return Err(Failure::invalid_input(format!(
            "config.subnet_cidr: canonical CIDR format required ({ip}/{prefix})"
        )));
    }
    if !is_rfc1918_network(raw, prefix) {
        return Err(Failure::invalid_input(
            "config.subnet_cidr: must lie within RFC 1918 private space (10/8, 172.16/12, 192.168/16)",
        ));
    }
    Ok(ParsedSubnet {
        network: raw,
        prefix,
        mask,
        broadcast: raw | !mask,
        gateway: raw + 1,
    })
}

pub fn validate_domain_name(value: &str) -> Result<()> {
    if value.is_empty() {
        return Ok(());
    }
    if value.len() > 128 || value.trim() != value {
        return Err(Failure::invalid_input(
            "config.domain_name: empty or 1..128 ASCII DNS domain required",
        ));
    }
    for label in value.split('.') {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(Failure::invalid_input(format!(
                "config.domain_name: invalid DNS domain syntax {value:?}"
            )));
        }
    }
    Ok(())
}

impl DhcpConfig {
    pub fn parsed_subnet(&self) -> Result<ParsedSubnet> {
        parse_subnet_cidr(&self.subnet_cidr)
    }

    pub fn gateway_ip(&self) -> Result<String> {
        Ok(self.parsed_subnet()?.gateway_ip().to_string())
    }

    pub fn subnet_mask(&self) -> Result<String> {
        Ok(self.parsed_subnet()?.netmask_ip().to_string())
    }

    pub fn validate(&self) -> Result<()> {
        let subnet = parse_subnet_cidr(&self.subnet_cidr)?;
        let server_raw = u32::from(parse_canonical_ipv4(&self.server_ip, "config.server_ip")?);
        if server_raw <= subnet.network || server_raw >= subnet.broadcast {
            return Err(Failure::invalid_input(format!(
                "config.server_ip: must be a usable host inside {}",
                self.subnet_cidr
            )));
        }
        if server_raw == subnet.gateway {
            return Err(Failure::invalid_input(format!(
                "config.server_ip: cannot equal reserved bridge gateway {}",
                subnet.gateway_ip()
            )));
        }

        let start_raw = u32::from(parse_canonical_ipv4(&self.pool_start, "config.pool_start")?);
        let end_raw = u32::from(parse_canonical_ipv4(&self.pool_end, "config.pool_end")?);
        if start_raw <= subnet.network
            || start_raw >= subnet.broadcast
            || end_raw <= subnet.network
            || end_raw >= subnet.broadcast
        {
            return Err(Failure::invalid_input(format!(
                "config.pool_start/pool_end: must be usable hosts inside {}",
                self.subnet_cidr
            )));
        }
        if start_raw > end_raw {
            return Err(Failure::invalid_input(
                "config.pool_start: must be <= pool_end",
            ));
        }
        if start_raw <= subnet.gateway && subnet.gateway <= end_raw {
            return Err(Failure::invalid_input(format!(
                "config.pool: range must exclude reserved bridge gateway {}",
                subnet.gateway_ip()
            )));
        }
        if start_raw <= server_raw && server_raw <= end_raw {
            return Err(Failure::invalid_input(format!(
                "config.pool: range must exclude server_ip {}",
                self.server_ip
            )));
        }
        let pool_size = end_raw - start_raw + 1;
        if pool_size > MAX_POOL_SIZE {
            return Err(Failure::invalid_input(format!(
                "config.pool: size must be 1..{MAX_POOL_SIZE} addresses, got {pool_size}"
            )));
        }

        if !(MIN_LEASE_SECONDS..=MAX_LEASE_SECONDS).contains(&self.lease_seconds) {
            return Err(Failure::invalid_input(format!(
                "config.lease_seconds: integer {MIN_LEASE_SECONDS}..{MAX_LEASE_SECONDS} seconds required"
            )));
        }
        if !self.router_ip.is_empty() {
            validate_unicast_ipv4(&self.router_ip, "config.router_ip")?;
        }
        if !self.dns_server_ip.is_empty() {
            validate_unicast_ipv4(&self.dns_server_ip, "config.dns_server_ip")?;
        }
        validate_domain_name(&self.domain_name)?;

        let peer = normalized_mac(&self.test_peer_mac)?;
        if self.test_peer_mac != peer {
            return Err(Failure::invalid_input(
                "config.test_peer_mac: canonical lowercase unicast MAC required",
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
            .context("serializable DHCP config object")?;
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
}

pub fn config_args(c: &DhcpConfig) -> Result<Vec<String>> {
    c.validate()?;
    Ok(vec!["--config-json".into(), serde_json::to_string(c)?])
}

pub fn schema() -> Value {
    let ipv4 = json!({"type": "string", "format": "ipv4"});
    let optional_ipv4 = json!({"type": "string"});
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": [
            "subnet_cidr",
            "server_ip",
            "pool_start",
            "pool_end",
            "lease_seconds",
            "router_ip",
            "dns_server_ip",
            "domain_name",
            "authoritative",
            "test_peer_mac"
        ],
        "default": DhcpConfig::default(),
        "properties": {
            "subnet_cidr": {
                "type": "string",
                "pattern": "^([0-9]{1,3}\\.){3}[0-9]{1,3}/(2[4-8])$"
            },
            "server_ip": ipv4,
            "pool_start": ipv4,
            "pool_end": ipv4,
            "lease_seconds": {
                "type": "integer",
                "minimum": MIN_LEASE_SECONDS,
                "maximum": MAX_LEASE_SECONDS
            },
            "router_ip": optional_ipv4,
            "dns_server_ip": optional_ipv4,
            "domain_name": {
                "type": "string",
                "maxLength": 128
            },
            "authoritative": {
                "type": "boolean"
            },
            "test_peer_mac": {
                "type": "string",
                "pattern": "^[0-9a-fA-F]{2}(:[0-9a-fA-F]{2}){5}$"
            }
        },
        "notes": [
            "Backed by upstream dnsmasq 2.90 with port=0 (pure RFC 2131 / RFC 2132 DHCPv4, DNS completely disabled)",
            "Runs on an isolated dual-bridge owned-data-l2 network; never binds host physical LAN interfaces",
            "First host of subnet_cidr is reserved for the Docker data bridge gateway; server_ip and pool must exclude it"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_hash_and_strict_validation() {
        let c = DhcpConfig::default();
        c.validate().unwrap();
        assert_eq!(c.gateway_ip().unwrap(), "10.240.67.1");
        assert_eq!(c.subnet_mask().unwrap(), "255.255.255.0");
        assert_eq!(
            c.observer_hash().unwrap(),
            "768ca09ed9f1868f39ba81f93442fb6e16bc4ad90340493ad052f116f004b362"
        );

        let updated = c
            .patch(json!({
                "subnet_cidr": "192.168.250.0/28",
                "server_ip": "192.168.250.2",
                "pool_start": "192.168.250.5",
                "pool_end": "192.168.250.14",
                "lease_seconds": 120,
                "router_ip": "",
                "dns_server_ip": "",
                "domain_name": "",
                "authoritative": false,
                "test_peer_mac": "02:42:AC:11:67:AA"
            }))
            .unwrap();
        assert_eq!(updated.test_peer_mac, "02:42:ac:11:67:aa");
        assert_eq!(updated.gateway_ip().unwrap(), "192.168.250.1");
        assert_eq!(updated.subnet_mask().unwrap(), "255.255.255.240");

        for bad in [
            json!({}),
            json!({"unknown": 1}),
            json!({"subnet_cidr": null}),
            json!({"subnet_cidr": "8.8.8.0/24"}),
            json!({"subnet_cidr": "10.240.67.1/24"}),
            json!({"subnet_cidr": "10.240.67.0/23"}),
            json!({"subnet_cidr": "10.240.67.0/29"}),
            json!({"server_ip": "10.240.67.1"}),
            json!({"server_ip": "10.240.68.2"}),
            json!({"pool_start": "10.240.67.1", "pool_end": "10.240.67.10"}),
            json!({"pool_start": "10.240.67.2", "pool_end": "10.240.67.10"}),
            json!({"pool_start": "10.240.67.150", "pool_end": "10.240.67.50"}),
            json!({"pool_start": "10.240.67.10", "pool_end": "10.240.67.220"}),
            json!({"lease_seconds": 119}),
            json!({"lease_seconds": 86401}),
            json!({"router_ip": "127.0.0.1"}),
            json!({"dns_server_ip": "224.0.0.1"}),
            json!({"domain_name": "evil,opt=1"}),
            json!({"domain_name": "-bad.test"}),
            json!({"test_peer_mac": "01:80:c2:00:00:0e"}),
            json!({"test_peer_mac": "00:00:00:00:00:00"}),
        ] {
            assert!(c.patch(bad.clone()).is_err(), "should reject {bad}");
        }
    }

    #[test]
    fn cidr_overlap_detection_works() {
        let (a, pa) = parse_ipv4_cidr_loose("10.240.67.0/24").unwrap();
        let (b, pb) = parse_ipv4_cidr_loose("10.240.67.128/25").unwrap();
        let (c, pc) = parse_ipv4_cidr_loose("10.240.68.0/24").unwrap();
        let (d, pd) = parse_ipv4_cidr_loose("10.240.0.0/16").unwrap();
        assert!(cidrs_overlap(a, pa, b, pb));
        assert!(cidrs_overlap(a, pa, d, pd));
        assert!(!cidrs_overlap(a, pa, c, pc));
    }

    #[test]
    fn image_labels_require_all_schemas_and_dnsmasq_version() {
        let mut labels = serde_json::Map::new();
        for kind in IMAGE_SCHEMAS {
            labels.insert(
                format!("io.protocol-target-lab.dhcp-{kind}-schema"),
                json!("1"),
            );
        }
        labels.insert(
            "io.protocol-target-lab.dnsmasq-version".into(),
            json!(DNSMASQ_VERSION),
        );
        let value = Value::Object(labels);
        assert!(image_schemas_match(&value));

        for kind in IMAGE_SCHEMAS {
            let mut missing = value.clone();
            missing
                .as_object_mut()
                .unwrap()
                .remove(&format!("io.protocol-target-lab.dhcp-{kind}-schema"));
            assert!(!image_schemas_match(&missing), "missing {kind}");
        }

        let mut wrong_ver = value.clone();
        wrong_ver["io.protocol-target-lab.dnsmasq-version"] = json!("2.89");
        assert!(!image_schemas_match(&wrong_ver));
    }
}
