use crate::{
    api::ApiError,
    framework::{Failure, registry::Entry},
    manager::{Data, Shared},
    shared::managed,
};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::Ipv4Addr;

pub const MIN_STRATUM: u8 = 1;
pub const MAX_STRATUM: u8 = 15;
pub const CHRONY_LOCAL_REF_ID: &str = "127.127.1.1";
pub const CHRONY_LOCAL_REF_ID_HEX: &str = "0x7F7F0101";

#[derive(Clone, Copy, Debug)]
pub struct NtpServerSpec {
    pub role_id: &'static str,
    pub display_name: &'static str,
    pub instance_id: &'static str,
    pub profile: &'static str,
    pub rfc_label: &'static str,
    pub default_port: u16,
    pub path: &'static str,
    pub scheme: &'static str,
    pub worker_entry: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub role: &'static str,
    pub ip: Ipv4Addr,
    pub port: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NtpServerConfig {
    pub bind_ip: String,
    pub port: u16,
    pub stratum: u8,
    pub allow_cidr: String,
    pub ratelimit_enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NtpServerPatch {
    bind_ip: Option<String>,
    port: Option<u16>,
    stratum: Option<u8>,
    allow_cidr: Option<String>,
    ratelimit_enabled: Option<bool>,
}

impl NtpServerConfig {
    pub fn default_for(spec: &NtpServerSpec) -> Self {
        Self {
            bind_ip: "0.0.0.0".into(),
            port: spec.default_port,
            stratum: 2,
            allow_cidr: "0.0.0.0/0".into(),
            ratelimit_enabled: false,
        }
    }

    pub fn needs_privileged_port(&self) -> bool {
        self.port < 1024
    }

    pub fn probe_ip(&self) -> &str {
        if self.bind_ip == "0.0.0.0" {
            "127.0.0.1"
        } else {
            &self.bind_ip
        }
    }

    pub fn endpoint(&self) -> Result<Endpoint> {
        let ip = parse_bind_ip(&self.bind_ip)?;
        Ok(Endpoint {
            role: "port",
            ip,
            port: self.port,
        })
    }

    pub fn validate(&self) -> Result<()> {
        let _ = parse_bind_ip(&self.bind_ip)?;
        if self.port == 0 {
            return Err(Failure::invalid_input(
                "config.port: must be between 1 and 65535",
            ));
        }
        if !(MIN_STRATUM..=MAX_STRATUM).contains(&self.stratum) {
            return Err(Failure::invalid_input(format!(
                "config.stratum: must be between {MIN_STRATUM} and {MAX_STRATUM}"
            )));
        }
        validate_allow_cidr(&self.allow_cidr)?;
        Ok(())
    }

    pub fn patch(&self, value: Value) -> Result<Self> {
        if let Some(map) = value.as_object() {
            for (key, field) in map {
                if field.is_null() {
                    return Err(Failure::invalid_input(format!(
                        "config.{key}: null is not allowed"
                    )));
                }
            }
        }
        let patch: NtpServerPatch = serde_json::from_value(value)
            .map_err(|error| Failure::invalid_input(format!("config: {error}")))?;
        let mut next = self.clone();
        if let Some(v) = patch.bind_ip {
            next.bind_ip = v;
        }
        if let Some(v) = patch.port {
            next.port = v;
        }
        if let Some(v) = patch.stratum {
            next.stratum = v;
        }
        if let Some(v) = patch.allow_cidr {
            next.allow_cidr = v;
        }
        if let Some(v) = patch.ratelimit_enabled {
            next.ratelimit_enabled = v;
        }
        next.validate()?;
        Ok(next)
    }

    pub fn cases(&self) -> Vec<&'static str> {
        vec!["TIME_QUERY", "VERSION_COMPAT", "PROTOCOL_EDGE", "ALL"]
    }
}

pub fn parse_bind_ip(value: &str) -> Result<Ipv4Addr> {
    if value.trim() != value || value.is_empty() {
        return Err(Failure::invalid_input(
            "config.bind_ip: must be an IPv4 address without surrounding whitespace",
        ));
    }
    let ip: Ipv4Addr = value
        .parse()
        .context("config.bind_ip: must be a valid IPv4 address")
        .map_err(|err| Failure::invalid_input(err.to_string()))?;
    if ip.is_multicast() || ip == Ipv4Addr::BROADCAST {
        bail!(Failure::invalid_input(
            "config.bind_ip: cannot be multicast or broadcast"
        ));
    }
    Ok(ip)
}

pub fn validate_allow_cidr(value: &str) -> Result<(Ipv4Addr, u8)> {
    if value.trim() != value || value.is_empty() {
        return Err(Failure::invalid_input(
            "config.allow_cidr: must be an IPv4 CIDR (e.g. 0.0.0.0/0) without whitespace",
        ));
    }
    if value
        .bytes()
        .any(|b| !(b.is_ascii_digit() || b == b'.' || b == b'/'))
    {
        return Err(Failure::invalid_input(
            "config.allow_cidr: contains invalid characters; expected a.b.c.d/prefix",
        ));
    }
    let Some((ip_part, prefix_part)) = value.split_once('/') else {
        return Err(Failure::invalid_input(
            "config.allow_cidr: must contain '/' prefix length (e.g. 0.0.0.0/0)",
        ));
    };
    if prefix_part.is_empty() || prefix_part.len() > 2 || prefix_part.contains('/') {
        return Err(Failure::invalid_input(
            "config.allow_cidr: prefix length must be an integer between 0 and 32",
        ));
    }
    let ip: Ipv4Addr = ip_part
        .parse()
        .map_err(|_| Failure::invalid_input("config.allow_cidr: invalid IPv4 address"))?;
    let prefix: u8 = prefix_part
        .parse()
        .map_err(|_| Failure::invalid_input("config.allow_cidr: invalid prefix length"))?;
    if prefix > 32 {
        return Err(Failure::invalid_input(
            "config.allow_cidr: prefix length must be between 0 and 32",
        ));
    }
    Ok((ip, prefix))
}

pub fn schema(spec: &NtpServerSpec) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "bind_ip": {
                "type": "string",
                "default": "0.0.0.0",
                "description": "IPv4 address to bind (0.0.0.0 or a host unicast IPv4)"
            },
            "port": {
                "type": "integer",
                "minimum": 1,
                "maximum": 65535,
                "default": spec.default_port
            },
            "stratum": {
                "type": "integer",
                "minimum": MIN_STRATUM,
                "maximum": MAX_STRATUM,
                "default": 2
            },
            "allow_cidr": {
                "type": "string",
                "default": "0.0.0.0/0",
                "description": "Allowed client IPv4 CIDR mapped to chrony allow directive (local probe address is automatically allowed)"
            },
            "ratelimit_enabled": {
                "type": "boolean",
                "default": false
            }
        }
    })
}

pub fn details(
    spec: &NtpServerSpec,
    data: &Data,
    entry: Entry,
    image_error: Option<&str>,
) -> Value {
    let mut info = managed::details(data, entry, image_error);
    info["profile"] = json!(spec.profile);
    info["rfc"] = json!(spec.rfc_label);
    info["transport"] = json!("UDP");
    info
}

pub fn describe(
    spec: &'static NtpServerSpec,
    manager: Shared,
    entry: Entry,
) -> futures_util::future::BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(managed::describe(
        manager,
        entry,
        json!({
            "port": 11230,
            "stratum": 2,
            "allow_cidr": "0.0.0.0/0",
            "ratelimit_enabled": false
        }),
        json!({"method": "ALL", "path": spec.path}),
    ))
}

pub fn verification(spec: &NtpServerSpec, config: &NtpServerConfig) -> Value {
    json!({
        "cases": config.cases(),
        "paths": [spec.path],
        "path_label": "通道"
    })
}

pub fn connection(spec: &NtpServerSpec, config: &NtpServerConfig) -> Value {
    let host = if config.bind_ip == "0.0.0.0" {
        "<target-ip>"
    } else {
        config.bind_ip.as_str()
    };
    let base_url = format!("{}://{host}:{}", spec.scheme, config.port);
    let commands = vec![
        format!(
            "python3 -c \"import ntplib; r = ntplib.NTPClient().request('{host}', version=4, port={}); print(r.stratum, r.tx_time)\"",
            config.port
        ),
        format!("plabctl invoke {} --input request.json", spec.role_id),
    ];
    let notes = vec![
        format!(
            "{} · UDP {}:{} · chronyd 4.9 (-4 -d -x -U, cmdport 0, never touches host clock)",
            spec.rfc_label, config.bind_ip, config.port
        ),
        format!(
            "local stratum {} · allow {} · ratelimit={} · fixed wire RefID {} ({})",
            config.stratum,
            config.allow_cidr,
            if config.ratelimit_enabled {
                "interval 1 burst 8"
            } else {
                "disabled"
            },
            CHRONY_LOCAL_REF_ID,
            CHRONY_LOCAL_REF_ID_HEX
        ),
    ];
    json!({
        "base_url": base_url,
        "host": host,
        "port": config.port,
        "profile": spec.profile,
        "rfc": spec.rfc_label,
        "stratum": config.stratum,
        "allow_cidr": config.allow_cidr,
        "ratelimit_enabled": config.ratelimit_enabled,
        "ref_id": CHRONY_LOCAL_REF_ID,
        "ref_id_hex": CHRONY_LOCAL_REF_ID_HEX,
        "commands": commands,
        "notes": notes
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_SPEC: NtpServerSpec = NtpServerSpec {
        role_id: "sample_ntp_daemon",
        display_name: "Sample NTP",
        instance_id: "sample-ntp",
        profile: "ntp",
        rfc_label: "RFC 5905 NTPv4",
        default_port: 123,
        path: "ntp-udp",
        scheme: "ntp",
        worker_entry: "run_ntp_daemon.py",
    };

    #[test]
    fn validates_and_rejects_invalid_null_and_injection_fields() {
        let base = NtpServerConfig::default_for(&SAMPLE_SPEC);
        assert!(base.validate().is_ok());
        assert_eq!(base.port, 123);
        assert_eq!(base.stratum, 2);
        assert!(!base.ratelimit_enabled);
        assert_eq!(
            base.cases(),
            vec!["TIME_QUERY", "VERSION_COMPAT", "PROTOCOL_EDGE", "ALL"]
        );

        let patched = base
            .patch(json!({
                "port": 11230,
                "stratum": 4,
                "allow_cidr": "10.0.0.0/8",
                "ratelimit_enabled": true
            }))
            .unwrap();
        assert_eq!(patched.port, 11230);
        assert_eq!(patched.stratum, 4);
        assert_eq!(patched.allow_cidr, "10.0.0.0/8");
        assert!(patched.ratelimit_enabled);

        let conn = connection(&SAMPLE_SPEC, &patched);
        assert_eq!(conn["ref_id"], CHRONY_LOCAL_REF_ID);
        assert_eq!(conn["ref_id_hex"], CHRONY_LOCAL_REF_ID_HEX);

        for bad in [
            json!({"port": 0}),
            json!({"port": null}),
            json!({"stratum": 0}),
            json!({"stratum": 16}),
            json!({"bind_ip": "224.0.0.1"}),
            json!({"bind_ip": "255.255.255.255"}),
            json!({"bind_ip": " 127.0.0.1 "}),
            json!({"allow_cidr": "0.0.0.0"}),
            json!({"allow_cidr": "0.0.0.0/33"}),
            json!({"allow_cidr": "0.0.0.0/0\nallow all"}),
            json!({"allow_cidr": "0.0.0.0/0 "}),
            json!({"reference_id": "LOCL"}),
            json!({"unknown": 1}),
        ] {
            assert!(base.patch(bad.clone()).is_err(), "{bad}");
        }
    }
}
