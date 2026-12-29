use crate::framework::Failure;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::Ipv4Addr;

pub const PATH: &str = "ftp";
pub const CASES: [&str; 6] = [
    "BANNER_LOGIN",
    "LIST_RETR",
    "PASV_DATA",
    "AUTH_REJECT",
    "WRITE_ROUNDTRIP",
    "ALL",
];
pub const MIN_PASSIVE_PORT: u16 = 1024;
pub const MAX_PASSIVE_SPAN: u16 = 64;
pub const MIN_FILE_BYTES: u32 = 1024;
pub const MAX_FILE_BYTES: u32 = 1024 * 1024;
pub const MAX_CONNECTIONS: u16 = 128;
pub const MAX_BANNER_LEN: usize = 128;
pub const MAX_CREDENTIAL_LEN: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub role: &'static str,
    pub ip: Ipv4Addr,
    pub port: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FtpConfig {
    pub bind_ip: String,
    pub port: u16,
    pub passive_port_start: u16,
    pub passive_port_end: u16,
    pub masquerade_address: String,
    pub banner: String,
    pub anonymous_enabled: bool,
    pub allow_write: bool,
    pub username: String,
    pub password: String,
    pub max_file_bytes: u32,
    pub max_connections: u16,
}

impl Default for FtpConfig {
    fn default() -> Self {
        Self {
            bind_ip: "0.0.0.0".into(),
            port: 21,
            passive_port_start: 21100,
            passive_port_end: 21119,
            masquerade_address: String::new(),
            banner: "Protocol Target Lab FTP ready.".into(),
            anonymous_enabled: true,
            allow_write: false,
            username: "labftp".into(),
            password: "labpass".into(),
            max_file_bytes: 65536,
            max_connections: 32,
        }
    }
}

pub fn valid_banner(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_BANNER_LEN
        && !value.trim().is_empty()
        && value.bytes().all(|b| (0x20..=0x7E).contains(&b))
}

pub fn valid_credential(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_CREDENTIAL_LEN
        && value.bytes().all(|b| (0x21..=0x7E).contains(&b))
}

impl FtpConfig {
    pub fn patch(&self, value: Value) -> Result<Self> {
        serde_json::from_value::<FtpConfigPatch>(value)
            .map_err(|error| Failure::invalid_input(format!("config.patch: {error}")))?
            .apply(self.clone())
    }

    pub fn validate(&self) -> Result<()> {
        let ip: Ipv4Addr = self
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
        if self.passive_port_start < MIN_PASSIVE_PORT {
            return Err(Failure::invalid_input(
                "config.passive_port_start: must be between 1024 and 65535",
            ));
        }
        if self.passive_port_end < MIN_PASSIVE_PORT {
            return Err(Failure::invalid_input(
                "config.passive_port_end: must be between 1024 and 65535",
            ));
        }
        if self.passive_port_start > self.passive_port_end {
            return Err(Failure::invalid_input(
                "config.passive_port_start: must be <= passive_port_end",
            ));
        }
        let span = u32::from(self.passive_port_end - self.passive_port_start) + 1;
        if span > u32::from(MAX_PASSIVE_SPAN) {
            return Err(Failure::invalid_input(
                "config.passive_port_end: passive port range span must be 1..=64 ports",
            ));
        }
        if (self.passive_port_start..=self.passive_port_end).contains(&self.port) {
            return Err(Failure::invalid_input(
                "config.port: control port must not overlap passive_port_start..=passive_port_end",
            ));
        }
        if !self.masquerade_address.is_empty() {
            let masq: Ipv4Addr = self.masquerade_address.parse().map_err(|_| {
                Failure::invalid_input(
                    "config.masquerade_address: expected an empty string or valid unicast IPv4 address",
                )
            })?;
            if masq.is_unspecified() || masq.is_multicast() || masq.is_broadcast() {
                return Err(Failure::invalid_input(
                    "config.masquerade_address: expected a unicast IPv4 address (not 0.0.0.0, multicast, or broadcast)",
                ));
            }
        }
        if !valid_banner(&self.banner) {
            return Err(Failure::invalid_input(
                "config.banner: must be 1..128 printable ASCII characters without CR/LF",
            ));
        }
        if !valid_credential(&self.username) {
            return Err(Failure::invalid_input(
                "config.username: must be 1..64 printable ASCII characters without whitespace",
            ));
        }
        if self.username.eq_ignore_ascii_case("anonymous") {
            return Err(Failure::invalid_input(
                "config.username: 'anonymous' is reserved for anonymous_enabled",
            ));
        }
        if !valid_credential(&self.password) {
            return Err(Failure::invalid_input(
                "config.password: must be 1..64 printable ASCII characters without whitespace",
            ));
        }
        if !(MIN_FILE_BYTES..=MAX_FILE_BYTES).contains(&self.max_file_bytes) {
            return Err(Failure::invalid_input(
                "config.max_file_bytes: must be between 1024 and 1048576 bytes",
            ));
        }
        if !(1..=MAX_CONNECTIONS).contains(&self.max_connections) {
            return Err(Failure::invalid_input(
                "config.max_connections: must be between 1 and 128 concurrent connections",
            ));
        }
        Ok(())
    }

    pub fn needs_privileged_port(&self) -> bool {
        self.port < 1024
    }

    pub fn control_endpoint(&self) -> Result<Endpoint> {
        let ip: Ipv4Addr = self
            .bind_ip
            .parse()
            .map_err(|_| Failure::invalid_input("config.bind_ip: expected an IPv4 address"))?;
        Ok(Endpoint {
            role: "port",
            ip,
            port: self.port,
        })
    }

    pub fn passive_endpoints(&self) -> Result<Vec<Endpoint>> {
        let ip: Ipv4Addr = self
            .bind_ip
            .parse()
            .map_err(|_| Failure::invalid_input("config.bind_ip: expected an IPv4 address"))?;
        Ok((self.passive_port_start..=self.passive_port_end)
            .map(|port| Endpoint {
                role: "passive_port_range",
                ip,
                port,
            })
            .collect())
    }

    pub fn cases(&self) -> Vec<&'static str> {
        CASES
            .into_iter()
            .filter(|case| *case != "WRITE_ROUNDTRIP" || self.allow_write)
            .collect()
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
pub struct FtpConfigPatch {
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
    pub passive_port_start: Option<u16>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub passive_port_end: Option<u16>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub masquerade_address: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub banner: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub anonymous_enabled: Option<bool>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub allow_write: Option<bool>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub username: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub password: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_file_bytes: Option<u32>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_connections: Option<u16>,
}

impl FtpConfigPatch {
    pub fn apply(self, mut config: FtpConfig) -> Result<FtpConfig> {
        if self.bind_ip.is_none()
            && self.port.is_none()
            && self.passive_port_start.is_none()
            && self.passive_port_end.is_none()
            && self.masquerade_address.is_none()
            && self.banner.is_none()
            && self.anonymous_enabled.is_none()
            && self.allow_write.is_none()
            && self.username.is_none()
            && self.password.is_none()
            && self.max_file_bytes.is_none()
            && self.max_connections.is_none()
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
        if let Some(passive_port_start) = self.passive_port_start {
            config.passive_port_start = passive_port_start;
        }
        if let Some(passive_port_end) = self.passive_port_end {
            config.passive_port_end = passive_port_end;
        }
        if let Some(masquerade_address) = self.masquerade_address {
            config.masquerade_address = masquerade_address;
        }
        if let Some(banner) = self.banner {
            config.banner = banner;
        }
        if let Some(anonymous_enabled) = self.anonymous_enabled {
            config.anonymous_enabled = anonymous_enabled;
        }
        if let Some(allow_write) = self.allow_write {
            config.allow_write = allow_write;
        }
        if let Some(username) = self.username {
            config.username = username;
        }
        if let Some(password) = self.password {
            config.password = password;
        }
        if let Some(max_file_bytes) = self.max_file_bytes {
            config.max_file_bytes = max_file_bytes;
        }
        if let Some(max_connections) = self.max_connections {
            config.max_connections = max_connections;
        }
        config.validate()?;
        Ok(config)
    }
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "default": FtpConfig::default(),
        "required": [
            "bind_ip",
            "port",
            "passive_port_start",
            "passive_port_end",
            "masquerade_address",
            "banner",
            "anonymous_enabled",
            "allow_write",
            "username",
            "password",
            "max_file_bytes",
            "max_connections"
        ],
        "properties": {
            "bind_ip": {"type": "string", "format": "ipv4"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535},
            "passive_port_start": {"type": "integer", "minimum": MIN_PASSIVE_PORT, "maximum": 65535},
            "passive_port_end": {"type": "integer", "minimum": MIN_PASSIVE_PORT, "maximum": 65535},
            "masquerade_address": {
                "type": "string",
                "description": "Empty string for auto/none or a unicast IPv4 address for NAT PASV clients"
            },
            "banner": {
                "type": "string",
                "minLength": 1,
                "maxLength": MAX_BANNER_LEN,
                "pattern": "^[ -~]{1,128}$"
            },
            "anonymous_enabled": {"type": "boolean"},
            "allow_write": {"type": "boolean"},
            "username": {
                "type": "string",
                "minLength": 1,
                "maxLength": MAX_CREDENTIAL_LEN,
                "pattern": "^[!-~]{1,64}$"
            },
            "password": {
                "type": "string",
                "minLength": 1,
                "maxLength": MAX_CREDENTIAL_LEN,
                "pattern": "^[!-~]{1,64}$"
            },
            "max_file_bytes": {
                "type": "integer",
                "minimum": MIN_FILE_BYTES,
                "maximum": MAX_FILE_BYTES
            },
            "max_connections": {"type": "integer", "minimum": 1, "maximum": MAX_CONNECTIONS}
        },
        "notes": [
            "Unmodified pyftpdlib 2.2.0 RFC 959 FTP target backed by an isolated ephemeral container root with seeded fixtures (README.txt, sample.bin, pub/hello.txt)",
            "Default RFC 959 control port is 21; ports < 1024 grant only NET_BIND_SERVICE with --cap-drop ALL",
            "Passive data port range (passive_port_start..=passive_port_end) must lie in 1024..=65535, span 1..=64 ports, and stay disjoint from control port",
            "Configured password is never logged in plaintext and username 'anonymous' is reserved for anonymous_enabled"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;

    #[test]
    fn strict_configuration_and_case_gates_work() {
        let config = ProtocolConfig::from(FtpConfig::default());
        let encoded = serde_json::to_value(&config).unwrap();
        assert_eq!(
            ProtocolConfig::deserialize_for("ftp_server", encoded)
                .unwrap()
                .role_id(),
            "ftp_server"
        );
        for patch in [
            json!({}),
            json!({"bind_ip": "224.0.0.1"}),
            json!({"bind_ip": "255.255.255.255"}),
            json!({"port": 0}),
            json!({"port": 21105}),
            json!({"passive_port_start": 1023}),
            json!({"passive_port_start": 21125}),
            json!({"passive_port_end": 21099}),
            json!({"passive_port_end": 21164}),
            json!({"masquerade_address": "0.0.0.0"}),
            json!({"masquerade_address": "224.0.0.1"}),
            json!({"masquerade_address": "255.255.255.255"}),
            json!({"masquerade_address": "bad-ip"}),
            json!({"banner": ""}),
            json!({"banner": "   "}),
            json!({"banner": "line1\r\nline2"}),
            json!({"banner": "a".repeat(129)}),
            json!({"username": ""}),
            json!({"username": "anonymous"}),
            json!({"username": "ANONYMOUS"}),
            json!({"username": "bad user"}),
            json!({"password": ""}),
            json!({"password": "bad\tpass"}),
            json!({"max_file_bytes": 1023}),
            json!({"max_file_bytes": 1048577}),
            json!({"max_connections": 0}),
            json!({"max_connections": 129}),
            json!({"port": null}),
            json!({"unknown": 1}),
        ] {
            assert!(config.patch(patch.clone()).is_err(), "{patch}");
        }

        let defaults = FtpConfig::default();
        assert!(defaults.needs_privileged_port());
        assert_eq!(
            defaults.cases(),
            vec![
                "BANNER_LOGIN",
                "LIST_RETR",
                "PASV_DATA",
                "AUTH_REJECT",
                "ALL"
            ]
        );

        let writable = config
            .patch(json!({
                "port": 2121,
                "masquerade_address": "198.51.100.10",
                "anonymous_enabled": false,
                "allow_write": true
            }))
            .unwrap();
        let ProtocolConfig::Ftp(writable) = writable else {
            panic!("expected Ftp config");
        };
        assert!(!writable.needs_privileged_port());
        assert_eq!(
            writable.cases(),
            vec![
                "BANNER_LOGIN",
                "LIST_RETR",
                "PASV_DATA",
                "AUTH_REJECT",
                "WRITE_ROUNDTRIP",
                "ALL"
            ]
        );
    }
}
