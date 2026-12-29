use crate::{framework::Failure, model::ProtocolConfig};
use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::net::Ipv4Addr;

pub const BIRD_VERSION: &str = "2.20.1";
pub const RUNTIME_LABEL: &str = "io.protocol-target-lab.rip-runtime-id";
pub const NETWORK_KIND: &str = "rip-owned-data-l2";
pub const EXECUTION_BUDGET_SECS: u64 = 45;
pub const CLEANUP_BUDGET_SECS: u64 = 15;

pub const MIN_UPDATE_TIME: u16 = 2;
pub const MAX_UPDATE_TIME: u16 = 60;
pub const MIN_TIMEOUT_TIME: u16 = 10;
pub const MAX_TIMEOUT_TIME: u16 = 300;
pub const MIN_ADVERTISED_ROUTES: usize = 1;
pub const MAX_ADVERTISED_ROUTES: usize = 8;

pub const V1_CASES: &[&str] = &[
    "REQUEST_TABLE",
    "ROUTE_LEARN_WITHDRAW",
    "VERSION_AND_MALFORMED",
    "ALL",
];
pub const V2_CASES: &[&str] = &[
    "REQUEST_TABLE",
    "ROUTE_LEARN_WITHDRAW",
    "VERSION_AND_MALFORMED",
    "AUTH_REJECT",
    "ALL",
];

#[derive(Clone, Copy)]
pub struct RipSpec {
    pub role_id: &'static str,
    pub display_name: &'static str,
    pub instance_id: &'static str,
    pub rip_version: u8,
    pub supports_auth: bool,
    pub rfc_label: &'static str,
    pub mode_label: &'static str,
    pub tag: &'static str,
    pub mgmt_bridge_prefix: &'static str,
    pub data_bridge_prefix: &'static str,
    pub observer_port: u16,
    pub path: &'static str,
    pub worker_entry: &'static str,
    pub verify_entry: &'static str,
    pub default_subnet_cidr: &'static str,
    pub default_router_ip: &'static str,
    pub default_peer_ip: &'static str,
    pub default_router_id: &'static str,
    pub default_advertised_routes: &'static [&'static str],
    pub cases: &'static [&'static str],
    pub extract_config: fn(&ProtocolConfig) -> Option<RipCommonConfig>,
    pub into_protocol: fn(RipCommonConfig) -> ProtocolConfig,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RipCommonConfig {
    pub subnet_cidr: String,
    pub router_ip: String,
    pub peer_ip: String,
    pub router_id: String,
    pub update_time: u16,
    pub timeout_time: u16,
    pub advertised_routes: Vec<String>,
    pub auth_mode: String,
    pub auth_password: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParsedSubnet {
    pub network: u32,
    pub broadcast: u32,
    pub mask: u32,
    pub prefix: u8,
    pub gateway: u32,
}

pub fn parse_subnet_cidr(raw: &str) -> Result<ParsedSubnet> {
    if raw != raw.trim() || !raw.contains('/') {
        return Err(Failure::invalid_input(
            "config.subnet_cidr: must be CIDR notation (e.g. 10.240.51.0/24)",
        ));
    }
    let (ip_str, prefix_str) = raw
        .split_once('/')
        .context("config.subnet_cidr: missing /prefix")?;
    let ip: Ipv4Addr = ip_str
        .parse()
        .map_err(|_| Failure::invalid_input("config.subnet_cidr: invalid IPv4 address"))?;
    let prefix: u8 = prefix_str
        .parse()
        .map_err(|_| Failure::invalid_input("config.subnet_cidr: invalid prefix length"))?;
    if prefix.to_string() != prefix_str || ip.to_string() != ip_str {
        return Err(Failure::invalid_input(
            "config.subnet_cidr: must use canonical IPv4 CIDR notation without leading zeros or signs",
        ));
    }
    if !(24..=28).contains(&prefix) {
        return Err(Failure::invalid_input(
            "config.subnet_cidr: prefix length must be between /24 and /28",
        ));
    }
    let mask = (!0u32) << (32 - prefix);
    let ip_u32 = u32::from(ip);
    if (ip_u32 & mask) != ip_u32 {
        return Err(Failure::invalid_input(
            "config.subnet_cidr: host bits must be zero (provide the network address)",
        ));
    }
    let octets = ip.octets();
    let is_rfc1918 = octets[0] == 10
        || (octets[0] == 172 && (16..=31).contains(&octets[1]))
        || (octets[0] == 192 && octets[1] == 168);
    if !is_rfc1918 {
        return Err(Failure::invalid_input(
            "config.subnet_cidr: must lie inside RFC 1918 private space (10/8, 172.16/12, or 192.168/16)",
        ));
    }
    let broadcast = ip_u32 | !mask;
    Ok(ParsedSubnet {
        network: ip_u32,
        broadcast,
        mask,
        prefix,
        gateway: ip_u32 + 1,
    })
}

pub fn parse_ipv4_cidr_loose(raw: &str) -> Option<(u32, u8)> {
    let (ip_str, prefix_str) = raw.split_once('/')?;
    let ip: Ipv4Addr = ip_str.parse().ok()?;
    let prefix: u8 = prefix_str.parse().ok()?;
    if prefix > 32 {
        return None;
    }
    let mask = if prefix == 0 {
        0
    } else {
        (!0u32) << (32 - prefix)
    };
    Some((u32::from(ip) & mask, prefix))
}

pub fn cidrs_overlap(net_a: u32, prefix_a: u8, net_b: u32, prefix_b: u8) -> bool {
    let min_prefix = prefix_a.min(prefix_b);
    let mask = if min_prefix == 0 {
        0
    } else {
        (!0u32) << (32 - min_prefix)
    };
    (net_a & mask) == (net_b & mask)
}

fn parse_strict_ipv4(raw: &str, field: &str) -> Result<Ipv4Addr> {
    if raw != raw.trim() || raw.is_empty() {
        return Err(Failure::invalid_input(format!(
            "config.{field}: must be a valid IPv4 address"
        )));
    }
    raw.parse::<Ipv4Addr>()
        .map_err(|_| Failure::invalid_input(format!("config.{field}: invalid IPv4 address")))
}

fn classful_prefixlen(ip: Ipv4Addr) -> Option<u8> {
    match ip.octets()[0] {
        1..=126 => Some(8),
        128..=191 => Some(16),
        192..=223 => Some(24),
        _ => None,
    }
}

fn is_routable_unicast_net(net_u32: u32, prefix: u8) -> bool {
    let first = (net_u32 >> 24) as u8;
    if first == 0 || first == 127 || first >= 224 {
        return false;
    }
    // Reject 169.254.0.0/16 link-local overlap.
    let link_local = u32::from(Ipv4Addr::new(169, 254, 0, 0));
    if cidrs_overlap(net_u32, prefix, link_local, 16) {
        return false;
    }
    true
}

fn valid_auth_password(raw: &str) -> bool {
    let len = raw.len();
    (1..=16).contains(&len)
        && raw
            .bytes()
            .all(|b| (0x21..=0x7e).contains(&b) && b != b'"' && b != b'\\' && b != b';')
}

impl RipCommonConfig {
    pub fn default_for(spec: &RipSpec) -> Self {
        Self {
            subnet_cidr: spec.default_subnet_cidr.into(),
            router_ip: spec.default_router_ip.into(),
            peer_ip: spec.default_peer_ip.into(),
            router_id: spec.default_router_id.into(),
            update_time: 5,
            timeout_time: 30,
            advertised_routes: spec
                .default_advertised_routes
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            auth_mode: if spec.supports_auth {
                "none".into()
            } else {
                String::new()
            },
            auth_password: if spec.supports_auth {
                "labripv2".into()
            } else {
                String::new()
            },
        }
    }

    pub fn gateway_ip(&self) -> Result<String> {
        Ok(Ipv4Addr::from(parse_subnet_cidr(&self.subnet_cidr)?.gateway).to_string())
    }

    pub fn validate(&self, spec: &RipSpec) -> Result<()> {
        let subnet = parse_subnet_cidr(&self.subnet_cidr)?;
        let router_ip = parse_strict_ipv4(&self.router_ip, "router_ip")?;
        let peer_ip = parse_strict_ipv4(&self.peer_ip, "peer_ip")?;
        let router_id = parse_strict_ipv4(&self.router_id, "router_id")?;

        for (name, ip) in [("router_ip", router_ip), ("peer_ip", peer_ip)] {
            let val = u32::from(ip);
            if (val & subnet.mask) != subnet.network
                || val == subnet.network
                || val == subnet.broadcast
            {
                return Err(Failure::invalid_input(format!(
                    "config.{name}: must be a usable host inside {}",
                    self.subnet_cidr
                )));
            }
            if val == subnet.gateway {
                return Err(Failure::invalid_input(format!(
                    "config.{name}: cannot equal reserved bridge gateway {}",
                    Ipv4Addr::from(subnet.gateway)
                )));
            }
        }
        if router_ip == peer_ip {
            return Err(Failure::invalid_input(
                "config.peer_ip: must differ from router_ip",
            ));
        }

        if router_id.is_unspecified()
            || router_id.is_broadcast()
            || router_id.is_multicast()
            || router_id.is_loopback()
        {
            return Err(Failure::invalid_input(
                "config.router_id: must be a non-zero unicast IPv4 router identifier",
            ));
        }

        if !(MIN_UPDATE_TIME..=MAX_UPDATE_TIME).contains(&self.update_time) {
            return Err(Failure::invalid_input(format!(
                "config.update_time: must be between {MIN_UPDATE_TIME} and {MAX_UPDATE_TIME} seconds"
            )));
        }
        if !(MIN_TIMEOUT_TIME..=MAX_TIMEOUT_TIME).contains(&self.timeout_time) {
            return Err(Failure::invalid_input(format!(
                "config.timeout_time: must be between {MIN_TIMEOUT_TIME} and {MAX_TIMEOUT_TIME} seconds"
            )));
        }
        if self.timeout_time < self.update_time.saturating_mul(3) {
            return Err(Failure::invalid_input(
                "config.timeout_time: must be at least update_time * 3",
            ));
        }

        if !(MIN_ADVERTISED_ROUTES..=MAX_ADVERTISED_ROUTES).contains(&self.advertised_routes.len())
        {
            return Err(Failure::invalid_input(format!(
                "config.advertised_routes: must contain {MIN_ADVERTISED_ROUTES}..{MAX_ADVERTISED_ROUTES} prefixes"
            )));
        }
        let mut seen = std::collections::BTreeSet::new();
        for (idx, raw) in self.advertised_routes.iter().enumerate() {
            if raw != raw.trim() || !raw.contains('/') {
                return Err(Failure::invalid_input(format!(
                    "config.advertised_routes[{idx}]: must be a strict IPv4 CIDR string"
                )));
            }
            let (ip_str, prefix_str) = raw.split_once('/').unwrap();
            let ip: Ipv4Addr = ip_str.parse().map_err(|_| {
                Failure::invalid_input(format!(
                    "config.advertised_routes[{idx}]: invalid IPv4 address"
                ))
            })?;
            let prefix: u8 = prefix_str.parse().map_err(|_| {
                Failure::invalid_input(format!(
                    "config.advertised_routes[{idx}]: invalid prefix length"
                ))
            })?;
            if prefix.to_string() != prefix_str || ip.to_string() != ip_str {
                return Err(Failure::invalid_input(format!(
                    "config.advertised_routes[{idx}]: must use canonical IPv4 CIDR notation without leading zeros or signs"
                )));
            }
            if prefix == 0 || prefix > 32 {
                return Err(Failure::invalid_input(format!(
                    "config.advertised_routes[{idx}]: prefix length out of range"
                )));
            }
            let mask = (!0u32) << (32 - prefix);
            let net_u32 = u32::from(ip);
            if (net_u32 & mask) != net_u32 {
                return Err(Failure::invalid_input(format!(
                    "config.advertised_routes[{idx}]: host bits must be zero"
                )));
            }
            if !is_routable_unicast_net(net_u32, prefix) {
                return Err(Failure::invalid_input(format!(
                    "config.advertised_routes[{idx}]: must be a routable unicast IPv4 network"
                )));
            }
            if cidrs_overlap(net_u32, prefix, subnet.network, subnet.prefix) {
                return Err(Failure::invalid_input(format!(
                    "config.advertised_routes[{idx}]: must not overlap data subnet {}",
                    self.subnet_cidr
                )));
            }
            if spec.rip_version == 1 {
                if classful_prefixlen(ip) != Some(prefix) {
                    return Err(Failure::invalid_input(format!(
                        "config.advertised_routes[{idx}]: RIPv1 requires a classful IPv4 prefix (Class A /8, Class B /16, or Class C /24)"
                    )));
                }
            } else if !(8..=30).contains(&prefix) {
                return Err(Failure::invalid_input(format!(
                    "config.advertised_routes[{idx}]: RIPv2 prefix length must be /8../30"
                )));
            }
            let canonical = format!("{ip}/{prefix}");
            if !seen.insert(canonical.clone()) {
                return Err(Failure::invalid_input(format!(
                    "config.advertised_routes[{idx}]: duplicate prefix {canonical}"
                )));
            }
        }

        if spec.supports_auth {
            if self.auth_mode != "none" && self.auth_mode != "plaintext" {
                return Err(Failure::invalid_input(
                    "config.auth_mode: must be 'none' or 'plaintext'",
                ));
            }
            if !valid_auth_password(&self.auth_password) {
                return Err(Failure::invalid_input(
                    "config.auth_password: must be 1..16 printable ASCII characters without whitespace, quotes, backslash, or semicolon",
                ));
            }
        }

        Ok(())
    }

    pub fn to_wire_value(&self, spec: &RipSpec) -> Value {
        let mut map = Map::new();
        map.insert("advertised_routes".into(), json!(self.advertised_routes));
        if spec.supports_auth {
            map.insert("auth_mode".into(), json!(self.auth_mode));
            map.insert("auth_password".into(), json!(self.auth_password));
        }
        map.insert("peer_ip".into(), json!(self.peer_ip));
        map.insert("router_id".into(), json!(self.router_id));
        map.insert("router_ip".into(), json!(self.router_ip));
        map.insert("subnet_cidr".into(), json!(self.subnet_cidr));
        map.insert("timeout_time".into(), json!(self.timeout_time));
        map.insert("update_time".into(), json!(self.update_time));
        Value::Object(map)
    }

    pub fn observer_hash(&self, spec: &RipSpec) -> Result<String> {
        self.validate(spec)?;
        let raw = serde_json::to_string(&self.to_wire_value(spec))?;
        Ok(format!("{:x}", Sha256::digest(raw.as_bytes())))
    }

    pub fn patch(&self, spec: &RipSpec, value: Value) -> Result<Self> {
        let Some(obj) = value.as_object() else {
            return Err(Failure::invalid_input("config patch must be a JSON object"));
        };
        if obj.is_empty() {
            return Err(Failure::invalid_input(
                "config patch must modify at least one field",
            ));
        }
        let mut next = self.clone();
        for (k, v) in obj {
            match k.as_str() {
                "subnet_cidr" => {
                    next.subnet_cidr = v
                        .as_str()
                        .ok_or_else(|| {
                            Failure::invalid_input("config.subnet_cidr: must be string")
                        })?
                        .to_owned();
                }
                "router_ip" => {
                    next.router_ip = v
                        .as_str()
                        .ok_or_else(|| Failure::invalid_input("config.router_ip: must be string"))?
                        .to_owned();
                }
                "peer_ip" => {
                    next.peer_ip = v
                        .as_str()
                        .ok_or_else(|| Failure::invalid_input("config.peer_ip: must be string"))?
                        .to_owned();
                }
                "router_id" => {
                    next.router_id = v
                        .as_str()
                        .ok_or_else(|| Failure::invalid_input("config.router_id: must be string"))?
                        .to_owned();
                }
                "update_time" => {
                    let n = v.as_u64().ok_or_else(|| {
                        Failure::invalid_input("config.update_time: must be integer")
                    })?;
                    next.update_time = u16::try_from(n).map_err(|_| {
                        Failure::invalid_input("config.update_time: integer out of range")
                    })?;
                }
                "timeout_time" => {
                    let n = v.as_u64().ok_or_else(|| {
                        Failure::invalid_input("config.timeout_time: must be integer")
                    })?;
                    next.timeout_time = u16::try_from(n).map_err(|_| {
                        Failure::invalid_input("config.timeout_time: integer out of range")
                    })?;
                }
                "advertised_routes" => {
                    let arr = v.as_array().ok_or_else(|| {
                        Failure::invalid_input("config.advertised_routes: must be array of strings")
                    })?;
                    let mut routes = Vec::with_capacity(arr.len());
                    for item in arr {
                        let s = item.as_str().ok_or_else(|| {
                            Failure::invalid_input(
                                "config.advertised_routes: every item must be a string",
                            )
                        })?;
                        routes.push(s.to_owned());
                    }
                    next.advertised_routes = routes;
                }
                "auth_mode" if spec.supports_auth => {
                    next.auth_mode = v
                        .as_str()
                        .ok_or_else(|| Failure::invalid_input("config.auth_mode: must be string"))?
                        .to_owned();
                }
                "auth_password" if spec.supports_auth => {
                    next.auth_password = v
                        .as_str()
                        .ok_or_else(|| {
                            Failure::invalid_input("config.auth_password: must be string")
                        })?
                        .to_owned();
                }
                other => {
                    return Err(Failure::invalid_input(format!(
                        "unknown config field: {other}"
                    )));
                }
            }
        }
        next.validate(spec)?;
        Ok(next)
    }
}

pub fn config_args(spec: &RipSpec, config: &RipCommonConfig) -> Result<Vec<String>> {
    config.validate(spec)?;
    Ok(vec![
        "--config-json".into(),
        serde_json::to_string(&config.to_wire_value(spec))?,
    ])
}

pub fn image_schemas_match(labels: &Value) -> bool {
    labels["io.protocol-target-lab.rip-response-schema"] == "1"
        && labels["io.protocol-target-lab.rip-client-schema"] == "1"
        && labels["io.protocol-target-lab.rip-observer-schema"] == "1"
        && labels["io.protocol-target-lab.bird-version"] == BIRD_VERSION
}

pub fn schema(spec: &RipSpec) -> Value {
    let mut properties = json!({
        "subnet_cidr": {
            "type": "string",
            "default": spec.default_subnet_cidr,
            "description": "RFC 1918 private IPv4 /24../28 subnet for the isolated data bridge (.1 reserved as gateway)"
        },
        "router_ip": {
            "type": "string",
            "default": spec.default_router_ip,
            "description": "Static IPv4 address of the BIRD router on the isolated data bridge"
        },
        "peer_ip": {
            "type": "string",
            "default": spec.default_peer_ip,
            "description": "Static IPv4 address assigned to the disposable built-in verification peer on the data bridge"
        },
        "router_id": {
            "type": "string",
            "default": spec.default_router_id,
            "description": "Non-zero unicast IPv4 router id written to bird.conf"
        },
        "update_time": {
            "type": "integer",
            "minimum": MIN_UPDATE_TIME,
            "maximum": MAX_UPDATE_TIME,
            "default": 5,
            "description": "BIRD RIP periodic update interval in seconds (2..60)"
        },
        "timeout_time": {
            "type": "integer",
            "minimum": MIN_TIMEOUT_TIME,
            "maximum": MAX_TIMEOUT_TIME,
            "default": 30,
            "description": "BIRD RIP route timeout in seconds (10..300, >= update_time * 3)"
        },
        "advertised_routes": {
            "type": "array",
            "minItems": MIN_ADVERTISED_ROUTES,
            "maxItems": MAX_ADVERTISED_ROUTES,
            "items": { "type": "string" },
            "default": spec.default_advertised_routes,
            "description": if spec.rip_version == 1 {
                "1..8 unique classful IPv4 prefixes (Class A /8, Class B /16, or Class C /24) advertised via RIPv1"
            } else {
                "1..8 unique CIDR/VLSM IPv4 prefixes (/8../30) advertised via RIPv2"
            }
        }
    });
    let mut required = vec![
        "subnet_cidr",
        "router_ip",
        "peer_ip",
        "router_id",
        "update_time",
        "timeout_time",
        "advertised_routes",
    ];
    if spec.supports_auth {
        if let Some(map) = properties.as_object_mut() {
            map.insert(
                "auth_mode".into(),
                json!({
                    "type": "string",
                    "enum": ["none", "plaintext"],
                    "default": "none",
                    "description": "RFC 2453 RIPv2 authentication mode (none or plaintext)"
                }),
            );
            map.insert(
                "auth_password".into(),
                json!({
                    "type": "string",
                    "minLength": 1,
                    "maxLength": 16,
                    "default": "labripv2",
                    "description": "RFC 2453 RIPv2 plaintext password (1..16 printable ASCII chars without whitespace, quotes, backslash, or semicolon; redacted from logs and reports)"
                }),
            );
        }
        required.extend(["auth_mode", "auth_password"]);
    }
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": required,
        "properties": properties
    })
}

pub fn verification_spec(spec: &RipSpec) -> Value {
    json!({
        "cases": spec.cases,
        "paths": [spec.path],
        "path_label": format!("{} 验证套件", spec.rfc_label)
    })
}

pub fn connection_basic(spec: &RipSpec, config: &RipCommonConfig, image: Option<&str>) -> Value {
    let gateway_ip = config.gateway_ip().unwrap_or_default();
    let mut obj = json!({
        "transport": "UDP",
        "port": 520,
        "rip_version": spec.rip_version,
        "rfc": spec.rfc_label,
        "mode": spec.mode_label,
        "link_mode": "owned-data-l2",
        "subnet_cidr": config.subnet_cidr,
        "gateway_ip": gateway_ip,
        "router_ip": config.router_ip,
        "peer_ip": config.peer_ip,
        "router_id": config.router_id,
        "update_time": config.update_time,
        "timeout_time": config.timeout_time,
        "advertised_routes": config.advertised_routes,
        "observer_port": spec.observer_port,
        "access": {"available": false, "reason": "workspace is not running"},
        "tool_commands": [],
        "image": image,
        "commands": [
            format!("plabctl describe {}", spec.role_id),
            format!("printf '%s\\n' '{{\"operation\":\"runtime\",\"input\":null}}' | plabctl invoke {} --input -", spec.role_id),
            format!("printf '%s\\n' '{{\"operation\":\"verification.start\",\"input\":{{\"method\":\"ALL\",\"path\":\"{}\"}}}}' | plabctl invoke {} --input -", spec.path, spec.role_id)
        ],
        "notes": [
            format!("Runs upstream BIRD {BIRD_VERSION} ({}, {}, version only on) bound exclusively to the isolated data bridge", spec.rfc_label, spec.mode_label),
            "protocol kernel is omitted so BIRD never modifies container or host kernel routing tables",
            format!("Private read-only observer listens on management IPv4 TCP {} only (never published to host ports)", spec.observer_port),
            "External RIP peers/fuzzers may join the isolated data network on UDP 520 (source port 520 required by RFC 1058/2453)"
        ]
    });
    if spec.supports_auth
        && let Some(map) = obj.as_object_mut()
    {
        // Never include plaintext auth_password in connection metadata.
        map.insert("auth_mode".into(), json!(config.auth_mode));
        map.insert(
            "auth_configured".into(),
            json!(config.auth_mode == "plaintext"),
        );
    }
    obj
}

pub fn check_expected_report_count(
    spec: &RipSpec,
    config: &RipCommonConfig,
    method: &str,
) -> usize {
    if method != "ALL" {
        return 1;
    }
    if spec.supports_auth && config.auth_mode == "plaintext" {
        4
    } else {
        3
    }
}

pub fn validate_method(spec: &RipSpec, config: &RipCommonConfig, method: &str) -> Result<()> {
    if !spec.cases.contains(&method) {
        return Err(Failure::invalid_input(format!(
            "config.test: select a valid {} verification case or ALL",
            spec.rfc_label
        )));
    }
    if method == "AUTH_REJECT" && !(spec.supports_auth && config.auth_mode == "plaintext") {
        return Err(Failure::invalid_input(
            "config.test: AUTH_REJECT requires RIPv2 with auth_mode=plaintext",
        ));
    }
    Ok(())
}

const STRUCTURAL_REPORT_KEYS: &[&str] = &[
    "protocol",
    "rip_version",
    "passed",
    "seconds",
    "scope",
    "name",
    "auth_mode",
    "invalid_auth_sent",
    "auth_enabled",
    "target",
    "update_destination",
    "synthetic_prefix",
    "expected_prefixes",
    "expected_next_hop",
    "probe_prefix",
    "wrong_version_prefix",
    "command",
    "command_name",
    "version",
    "auth_present",
    "auth_type",
    "prefix",
    "netmask",
    "next_hop",
    "source",
    "route_type",
    "interface",
    "since",
];

fn inspect_report_for_secret(value: &Value, secret: &str, parent_key: Option<&str>) -> Result<()> {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                if k.to_ascii_lowercase().contains("password") {
                    bail!("RIP verification report unexpectedly contained password key '{k}'");
                }
                inspect_report_for_secret(v, secret, Some(k.as_str()))?;
            }
        }
        Value::Array(items) => {
            for item in items {
                inspect_report_for_secret(item, secret, parent_key)?;
            }
        }
        Value::String(text) => {
            let is_structural = parent_key.is_some_and(|k| STRUCTURAL_REPORT_KEYS.contains(&k));
            if !is_structural && text.contains(secret) {
                bail!(
                    "RIP verification report leaked auth_password in field '{}'",
                    parent_key.unwrap_or("<root>")
                );
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn require_no_secret_leak(
    spec: &RipSpec,
    config: &RipCommonConfig,
    report: &Value,
) -> Result<()> {
    if spec.supports_auth && config.auth_mode == "plaintext" && !config.auth_password.is_empty() {
        inspect_report_for_secret(report, &config.auth_password, None)?;
    }
    Ok(())
}
