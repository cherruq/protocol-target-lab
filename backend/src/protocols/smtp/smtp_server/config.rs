use crate::framework::Failure;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::Ipv4Addr;

pub const PATH: &str = "smtp";
pub const CASES: [&str; 6] = ["EHLO", "MAIL_FLOW", "STARTTLS", "AUTH", "LIMITS", "ALL"];
pub const MIN_MESSAGE_BYTES: u32 = 1024;
pub const MAX_MESSAGE_BYTES: u32 = 1024 * 1024;
pub const MAX_CONNECTIONS: u16 = 128;
pub const MAX_HOSTNAME_LEN: usize = 253;
pub const MAX_CREDENTIAL_LEN: usize = 64;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AuthMode {
    None,
    Optional,
    Required,
}

impl AuthMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Optional => "optional",
            Self::Required => "required",
        }
    }

    pub fn enabled(self) -> bool {
        !matches!(self, Self::None)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ResponseMode {
    Accept,
    RejectRcpt,
    TempfailData,
}

impl ResponseMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accept => "accept",
            Self::RejectRcpt => "reject_rcpt",
            Self::TempfailData => "tempfail_data",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub role: &'static str,
    pub ip: Ipv4Addr,
    pub port: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SmtpConfig {
    pub bind_ip: String,
    pub port: u16,
    pub hostname: String,
    pub starttls_enabled: bool,
    pub auth_mode: AuthMode,
    pub username: String,
    pub password: String,
    pub max_message_bytes: u32,
    pub max_connections: u16,
    pub response_mode: ResponseMode,
}

impl Default for SmtpConfig {
    fn default() -> Self {
        Self {
            bind_ip: "0.0.0.0".into(),
            port: 25,
            hostname: "mail.protocol-target-lab.test".into(),
            starttls_enabled: true,
            auth_mode: AuthMode::None,
            username: "labuser".into(),
            password: "labpass".into(),
            max_message_bytes: 65536,
            max_connections: 32,
            response_mode: ResponseMode::Accept,
        }
    }
}

pub fn valid_hostname(value: &str) -> bool {
    if value.is_empty() || value.len() > MAX_HOSTNAME_LEN || !value.is_ascii() {
        return false;
    }
    value.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

pub fn valid_credential(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_CREDENTIAL_LEN
        && value.bytes().all(|b| (0x21..=0x7E).contains(&b))
}

impl SmtpConfig {
    pub fn patch(&self, value: Value) -> Result<Self> {
        serde_json::from_value::<SmtpConfigPatch>(value)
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
        if !valid_hostname(&self.hostname) {
            return Err(Failure::invalid_input(
                "config.hostname: expected a valid ASCII DNS hostname (1..253 chars)",
            ));
        }
        if !valid_credential(&self.username) {
            return Err(Failure::invalid_input(
                "config.username: must be 1..64 printable ASCII characters without whitespace",
            ));
        }
        if !valid_credential(&self.password) {
            return Err(Failure::invalid_input(
                "config.password: must be 1..64 printable ASCII characters without whitespace",
            ));
        }
        if !(MIN_MESSAGE_BYTES..=MAX_MESSAGE_BYTES).contains(&self.max_message_bytes) {
            return Err(Failure::invalid_input(
                "config.max_message_bytes: must be between 1024 and 1048576 bytes",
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

    pub fn endpoint(&self) -> Result<Endpoint> {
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

    pub fn cases(&self) -> Vec<&'static str> {
        CASES
            .into_iter()
            .filter(|case| {
                (*case != "STARTTLS" || self.starttls_enabled)
                    && (*case != "AUTH" || self.auth_mode.enabled())
            })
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
pub struct SmtpConfigPatch {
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
    pub hostname: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub starttls_enabled: Option<bool>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub auth_mode: Option<AuthMode>,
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
    pub max_message_bytes: Option<u32>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_connections: Option<u16>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub response_mode: Option<ResponseMode>,
}

impl SmtpConfigPatch {
    pub fn apply(self, mut config: SmtpConfig) -> Result<SmtpConfig> {
        if self.bind_ip.is_none()
            && self.port.is_none()
            && self.hostname.is_none()
            && self.starttls_enabled.is_none()
            && self.auth_mode.is_none()
            && self.username.is_none()
            && self.password.is_none()
            && self.max_message_bytes.is_none()
            && self.max_connections.is_none()
            && self.response_mode.is_none()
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
        if let Some(hostname) = self.hostname {
            config.hostname = hostname;
        }
        if let Some(starttls_enabled) = self.starttls_enabled {
            config.starttls_enabled = starttls_enabled;
        }
        if let Some(auth_mode) = self.auth_mode {
            config.auth_mode = auth_mode;
        }
        if let Some(username) = self.username {
            config.username = username;
        }
        if let Some(password) = self.password {
            config.password = password;
        }
        if let Some(max_message_bytes) = self.max_message_bytes {
            config.max_message_bytes = max_message_bytes;
        }
        if let Some(max_connections) = self.max_connections {
            config.max_connections = max_connections;
        }
        if let Some(response_mode) = self.response_mode {
            config.response_mode = response_mode;
        }
        config.validate()?;
        Ok(config)
    }
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "default": SmtpConfig::default(),
        "required": [
            "bind_ip",
            "port",
            "hostname",
            "starttls_enabled",
            "auth_mode",
            "username",
            "password",
            "max_message_bytes",
            "max_connections",
            "response_mode"
        ],
        "properties": {
            "bind_ip": {"type": "string", "format": "ipv4"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535},
            "hostname": {
                "type": "string",
                "minLength": 1,
                "maxLength": MAX_HOSTNAME_LEN,
                "pattern": "^[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?(?:\\.[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?)*$"
            },
            "starttls_enabled": {"type": "boolean"},
            "auth_mode": {"type": "string", "enum": ["none", "optional", "required"]},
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
            "max_message_bytes": {
                "type": "integer",
                "minimum": MIN_MESSAGE_BYTES,
                "maximum": MAX_MESSAGE_BYTES
            },
            "max_connections": {"type": "integer", "minimum": 1, "maximum": MAX_CONNECTIONS},
            "response_mode": {
                "type": "string",
                "enum": ["accept", "reject_rcpt", "tempfail_data"]
            }
        },
        "notes": [
            "Unmodified aiosmtpd 1.4.6 RFC 5321 ESMTP target with bounded in-memory message sink (no disk persistence, no relay)",
            "Default RFC 5321 port is 25; ports < 1024 grant only NET_BIND_SERVICE with --cap-drop ALL",
            "When starttls_enabled is true, STARTTLS uses the repository shared lab TLS certificate (CN/SAN: protocol-target-lab.test)",
            "Configured password is used for AUTH PLAIN/LOGIN when auth_mode is optional or required and is never logged in plaintext"
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProtocolConfig;

    #[test]
    fn strict_configuration_and_case_gates_work() {
        let config = ProtocolConfig::from(SmtpConfig::default());
        let encoded = serde_json::to_value(&config).unwrap();
        assert_eq!(
            ProtocolConfig::deserialize_for("smtp_server", encoded)
                .unwrap()
                .role_id(),
            "smtp_server"
        );
        for patch in [
            json!({}),
            json!({"bind_ip": "224.0.0.1"}),
            json!({"bind_ip": "255.255.255.255"}),
            json!({"port": 0}),
            json!({"hostname": ""}),
            json!({"hostname": "-bad.test"}),
            json!({"hostname": "bad..test"}),
            json!({"hostname": "bad host"}),
            json!({"auth_mode": "cram_md5"}),
            json!({"username": ""}),
            json!({"username": "bad user"}),
            json!({"password": ""}),
            json!({"password": "bad\tpass"}),
            json!({"max_message_bytes": 1023}),
            json!({"max_message_bytes": 1048577}),
            json!({"max_connections": 0}),
            json!({"max_connections": 129}),
            json!({"response_mode": "drop"}),
            json!({"port": null}),
            json!({"unknown": 1}),
        ] {
            assert!(config.patch(patch.clone()).is_err(), "{patch}");
        }

        let defaults = SmtpConfig::default();
        assert!(defaults.needs_privileged_port());
        assert_eq!(
            defaults.cases(),
            vec!["EHLO", "MAIL_FLOW", "STARTTLS", "LIMITS", "ALL"]
        );

        let full = config
            .patch(json!({
                "port": 2525,
                "starttls_enabled": true,
                "auth_mode": "required",
                "response_mode": "tempfail_data"
            }))
            .unwrap();
        let ProtocolConfig::Smtp(full) = full else {
            panic!("expected Smtp config");
        };
        assert!(!full.needs_privileged_port());
        assert_eq!(
            full.cases(),
            vec!["EHLO", "MAIL_FLOW", "STARTTLS", "AUTH", "LIMITS", "ALL"]
        );

        let plain = config
            .patch(json!({"starttls_enabled": false, "auth_mode": "none"}))
            .unwrap();
        let ProtocolConfig::Smtp(plain) = plain else {
            panic!("expected Smtp config");
        };
        assert_eq!(plain.cases(), vec!["EHLO", "MAIL_FLOW", "LIMITS", "ALL"]);
    }
}
