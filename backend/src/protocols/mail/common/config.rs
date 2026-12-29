use crate::{
    api::ApiError,
    framework::{Failure, registry::Entry},
    manager::{Data, Shared},
    shared::managed,
};
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::Ipv4Addr;

pub const DOVECOT_VERSION: &str = "2.3.21.1";
pub const MAX_CONNECTIONS: u16 = 128;
pub const MAX_CREDENTIAL_LEN: usize = 64;

#[derive(Clone, Copy, Debug)]
pub struct MailSpec {
    pub role_id: &'static str,
    pub display_name: &'static str,
    pub instance_id: &'static str,
    pub profile: &'static str,
    pub rfc_label: &'static str,
    pub default_port: u16,
    pub default_tls_port: u16,
    pub scheme: &'static str,
    pub tls_scheme: &'static str,
    pub starttls_command: &'static str,
    pub list_case: &'static str,
    pub path: &'static str,
    pub worker_entry: &'static str,
    pub example_port: u16,
    pub example_tls_port: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub role: &'static str,
    pub ip: Ipv4Addr,
    pub port: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MailConfig {
    pub bind_ip: String,
    pub port: u16,
    pub tls_enabled: bool,
    pub tls_port: u16,
    pub username: String,
    pub password: String,
    pub allow_mailbox_write: bool,
    pub max_connections: u16,
}

fn present<'de, D, T>(deserializer: D) -> std::result::Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MailConfigPatch {
    #[serde(default, deserialize_with = "present")]
    bind_ip: Option<String>,
    #[serde(default, deserialize_with = "present")]
    port: Option<u16>,
    #[serde(default, deserialize_with = "present")]
    tls_enabled: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    tls_port: Option<u16>,
    #[serde(default, deserialize_with = "present")]
    username: Option<String>,
    #[serde(default, deserialize_with = "present")]
    password: Option<String>,
    #[serde(default, deserialize_with = "present")]
    allow_mailbox_write: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    max_connections: Option<u16>,
}

pub fn valid_username(value: &str) -> bool {
    let bytes = value.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= MAX_CREDENTIAL_LEN
        && bytes[0].is_ascii_alphanumeric()
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

pub fn valid_password(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_CREDENTIAL_LEN
        && value
            .bytes()
            .all(|b| (0x21..=0x7E).contains(&b) && b != b':')
}

pub fn parse_bind_ip(value: &str) -> Result<Ipv4Addr> {
    if value.is_empty() || value.trim() != value {
        return Err(Failure::invalid_input(
            "config.bind_ip: must be an IPv4 address without surrounding whitespace",
        ));
    }
    let ip: Ipv4Addr = value
        .parse()
        .map_err(|_| Failure::invalid_input("config.bind_ip: expected a valid IPv4 address"))?;
    if ip.to_string() != value {
        return Err(Failure::invalid_input(
            "config.bind_ip: must use canonical IPv4 notation",
        ));
    }
    if ip.is_multicast() || ip.is_broadcast() {
        return Err(Failure::invalid_input(
            "config.bind_ip: expected a unicast IPv4 address or 0.0.0.0",
        ));
    }
    Ok(ip)
}

impl MailConfig {
    pub fn default_for(spec: &MailSpec) -> Self {
        Self {
            bind_ip: "0.0.0.0".into(),
            port: spec.default_port,
            tls_enabled: false,
            tls_port: spec.default_tls_port,
            username: "labmail".into(),
            password: "labpass".into(),
            allow_mailbox_write: false,
            max_connections: 32,
        }
    }

    pub fn validate(&self) -> Result<()> {
        let _ = parse_bind_ip(&self.bind_ip)?;
        if self.port == 0 {
            return Err(Failure::invalid_input(
                "config.port: must be between 1 and 65535",
            ));
        }
        if self.tls_port == 0 {
            return Err(Failure::invalid_input(
                "config.tls_port: must be between 1 and 65535",
            ));
        }
        if self.tls_enabled && self.port == self.tls_port {
            return Err(Failure::invalid_input(
                "config.tls_port: must differ from port when tls_enabled is true",
            ));
        }
        if !valid_username(&self.username) {
            return Err(Failure::invalid_input(
                "config.username: must be 1..64 ASCII characters starting with a letter or digit (matching [A-Za-z0-9][A-Za-z0-9._-]{0,63})",
            ));
        }
        if !valid_password(&self.password) {
            return Err(Failure::invalid_input(
                "config.password: must be 1..64 printable ASCII characters without ':' or whitespace",
            ));
        }
        if !(1..=MAX_CONNECTIONS).contains(&self.max_connections) {
            return Err(Failure::invalid_input(format!(
                "config.max_connections: must be between 1 and {MAX_CONNECTIONS}"
            )));
        }
        Ok(())
    }

    pub fn patch(&self, value: Value) -> Result<Self> {
        let patch: MailConfigPatch = serde_json::from_value(value)
            .map_err(|error| Failure::invalid_input(format!("config.patch: {error}")))?;
        if patch.bind_ip.is_none()
            && patch.port.is_none()
            && patch.tls_enabled.is_none()
            && patch.tls_port.is_none()
            && patch.username.is_none()
            && patch.password.is_none()
            && patch.allow_mailbox_write.is_none()
            && patch.max_connections.is_none()
        {
            return Err(Failure::invalid_input(
                "config.patch: provide at least one configuration field",
            ));
        }
        let mut next = self.clone();
        if let Some(v) = patch.bind_ip {
            next.bind_ip = v;
        }
        if let Some(v) = patch.port {
            next.port = v;
        }
        if let Some(v) = patch.tls_enabled {
            next.tls_enabled = v;
        }
        if let Some(v) = patch.tls_port {
            next.tls_port = v;
        }
        if let Some(v) = patch.username {
            next.username = v;
        }
        if let Some(v) = patch.password {
            next.password = v;
        }
        if let Some(v) = patch.allow_mailbox_write {
            next.allow_mailbox_write = v;
        }
        if let Some(v) = patch.max_connections {
            next.max_connections = v;
        }
        next.validate()?;
        Ok(next)
    }

    pub fn needs_privileged_port(&self) -> bool {
        self.port < 1024 || (self.tls_enabled && self.tls_port < 1024)
    }

    pub fn probe_ip(&self) -> &str {
        if self.bind_ip == "0.0.0.0" {
            "127.0.0.1"
        } else {
            &self.bind_ip
        }
    }

    pub fn endpoints(&self) -> Result<Vec<Endpoint>> {
        let ip = parse_bind_ip(&self.bind_ip)?;
        let mut out = vec![Endpoint {
            role: "port",
            ip,
            port: self.port,
        }];
        if self.tls_enabled {
            out.push(Endpoint {
                role: "tls_port",
                ip,
                port: self.tls_port,
            });
        }
        Ok(out)
    }

    pub fn cases(&self, spec: &MailSpec) -> Vec<&'static str> {
        let mut out = vec!["BANNER_LOGIN", spec.list_case, "AUTH_REJECT"];
        if self.tls_enabled {
            out.push("TLS");
        }
        if self.allow_mailbox_write {
            out.push("WRITE_ROUNDTRIP");
        }
        out.push("ALL");
        out
    }
}

pub fn schema(spec: &MailSpec) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "default": MailConfig::default_for(spec),
        "required": [
            "bind_ip",
            "port",
            "tls_enabled",
            "tls_port",
            "username",
            "password",
            "allow_mailbox_write",
            "max_connections"
        ],
        "properties": {
            "bind_ip": {"type": "string", "format": "ipv4", "default": "0.0.0.0"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535, "default": spec.default_port},
            "tls_enabled": {"type": "boolean", "default": false},
            "tls_port": {"type": "integer", "minimum": 1, "maximum": 65535, "default": spec.default_tls_port},
            "username": {
                "type": "string",
                "minLength": 1,
                "maxLength": MAX_CREDENTIAL_LEN,
                "pattern": "^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                "default": "labmail"
            },
            "password": {
                "type": "string",
                "minLength": 1,
                "maxLength": MAX_CREDENTIAL_LEN,
                "pattern": "^[!-9;-~]{1,64}$",
                "default": "labpass"
            },
            "allow_mailbox_write": {"type": "boolean", "default": false},
            "max_connections": {"type": "integer", "minimum": 1, "maximum": MAX_CONNECTIONS, "default": 32}
        },
        "notes": [
            format!("Offline-compiled Dovecot {DOVECOT_VERSION} ({}) with ephemeral seeded Maildir (2 deterministic INBOX messages; reset on restart)", spec.rfc_label),
            format!("Default standard port is {} (TLS port {}); ports < 1024 grant NET_BIND_SERVICE alongside Dovecot minimal capabilities with --cap-drop ALL", spec.default_port, spec.default_tls_port),
            format!("When tls_enabled is true, both explicit {} on port and implicit {} on tls_port use shared/tls/lab.crt (CN/SAN: protocol-target-lab.test)", spec.starttls_command, spec.tls_scheme.to_uppercase()),
            "Configured password is stored only in container-private passwd-file and redacted from logs, UI, connection metadata, --health probes, and exported reports"
        ]
    })
}

pub fn details(spec: &MailSpec, data: &Data, entry: Entry, image_error: Option<&str>) -> Value {
    let mut info = managed::details(data, entry, image_error);
    info["profile"] = json!(spec.profile);
    info["rfc"] = json!(spec.rfc_label);
    info["supported_transports"] =
        json!(["TCP", spec.starttls_command, spec.tls_scheme.to_uppercase()]);
    info
}

pub fn describe(
    spec: &'static MailSpec,
    manager: Shared,
    entry: Entry,
) -> futures_util::future::BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(managed::describe(
        manager,
        entry,
        json!({
            "port": spec.example_port,
            "tls_enabled": true,
            "tls_port": spec.example_tls_port,
            "allow_mailbox_write": false
        }),
        json!({"method": "ALL", "path": spec.path}),
    ))
}

pub fn verification(spec: &MailSpec, config: &MailConfig) -> Value {
    json!({
        "cases": config.cases(spec),
        "paths": [spec.path],
        "path_label": "协议通道"
    })
}

pub fn connection(spec: &MailSpec, config: &MailConfig) -> Value {
    let host = if config.bind_ip == "0.0.0.0" {
        "<target-ip>"
    } else {
        config.bind_ip.as_str()
    };
    let base_url = format!("{}://{host}:{}", spec.scheme, config.port);
    let tls_url = if config.tls_enabled {
        Some(format!("{}://{host}:{}", spec.tls_scheme, config.tls_port))
    } else {
        None
    };
    let mut commands = vec![
        format!("nc -nv {host} {}", config.port),
        format!("plabctl invoke {} --input request.json", spec.role_id),
    ];
    let mut notes = vec![
        format!(
            "{} · Dovecot {DOVECOT_VERSION} · TCP {}:{} (max_connections={})",
            spec.rfc_label, config.bind_ip, config.port, config.max_connections
        ),
        format!(
            "测试账号：{}（口令已脱敏隐藏） · 邮箱写入：{}",
            config.username,
            if config.allow_mailbox_write {
                "允许（容器内临时 Maildir，重启后重置）"
            } else {
                "只读拦截（ACL + 只读 Maildir，保护预置测试邮件）"
            }
        ),
    ];
    if config.tls_enabled {
        commands.push(format!(
            "openssl s_client -starttls {} -connect {host}:{} -CAfile shared/tls/lab.crt -verify_hostname protocol-target-lab.test",
            spec.profile, config.port
        ));
        commands.push(format!(
            "openssl s_client -connect {host}:{} -CAfile shared/tls/lab.crt -verify_hostname protocol-target-lab.test",
            config.tls_port
        ));
        notes.push(format!(
            "TLS 已启用：端口 {} 支持显式 {}，端口 {} 支持隐式 {}（TLS 1.2+，CN/SAN: protocol-target-lab.test）",
            config.port,
            spec.starttls_command,
            config.tls_port,
            spec.tls_scheme.to_uppercase()
        ));
    } else {
        notes.push("TLS 未启用（仅明文 TCP 监听）".into());
    }
    json!({
        "base_url": base_url,
        "tls_url": tls_url,
        "host": host,
        "port": config.port,
        "tls_enabled": config.tls_enabled,
        "tls_port": if config.tls_enabled { Some(config.tls_port) } else { None },
        "profile": spec.profile,
        "rfc": spec.rfc_label,
        "username": config.username,
        "allow_mailbox_write": config.allow_mailbox_write,
        "max_connections": config.max_connections,
        "commands": commands,
        "notes": notes
    })
}

const STRUCTURAL_REPORT_KEYS: &[&str] = &[
    "name",
    "scope",
    "command",
    "protocol",
    "mode",
    "host",
    "username",
    "expect",
    "server_name",
    "verified_server_name",
    "tls_version",
    "cipher",
    "capabilities",
    "mailboxes",
    "banner",
    "user_reply",
    "quit_reply",
    "stls_reply",
    "dele_reply",
    "rset_reply",
    "retrieved_subjects",
    "noop_status",
    "logout_status",
    "fetched_marker",
];

fn inspect_report_for_secret(value: &Value, secret: &str, parent_key: Option<&str>) -> Result<()> {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                if k.to_ascii_lowercase().contains("password") {
                    bail!("mail verification report unexpectedly contained password key '{k}'");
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
                    "mail verification report leaked configured password in field '{}'",
                    parent_key.unwrap_or("<root>")
                );
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn require_no_secret_leak(config: &MailConfig, report: &Value) -> Result<()> {
    if !config.password.is_empty() {
        inspect_report_for_secret(report, &config.password, None)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_SPEC: MailSpec = MailSpec {
        role_id: "sample_mail",
        display_name: "Sample Mail",
        instance_id: "sample-mail",
        profile: "pop3",
        rfc_label: "RFC 1939 POP3",
        default_port: 110,
        default_tls_port: 995,
        scheme: "pop3",
        tls_scheme: "pop3s",
        starttls_command: "STLS",
        list_case: "LIST_RETR",
        path: "pop3",
        worker_entry: "run_pop_server.py",
        example_port: 11110,
        example_tls_port: 11995,
    };

    #[test]
    fn validates_mail_config_and_case_gating() {
        let defaults = MailConfig::default_for(&SAMPLE_SPEC);
        assert!(defaults.validate().is_ok());
        assert!(defaults.needs_privileged_port());
        assert_eq!(defaults.endpoints().unwrap().len(), 1);
        assert_eq!(
            defaults.cases(&SAMPLE_SPEC),
            vec!["BANNER_LOGIN", "LIST_RETR", "AUTH_REJECT", "ALL"]
        );

        let full = defaults
            .patch(json!({
                "port": 11110,
                "tls_enabled": true,
                "tls_port": 11995,
                "allow_mailbox_write": true,
                "max_connections": 64
            }))
            .unwrap();
        assert!(!full.needs_privileged_port());
        assert_eq!(full.endpoints().unwrap().len(), 2);
        assert_eq!(
            full.cases(&SAMPLE_SPEC),
            vec![
                "BANNER_LOGIN",
                "LIST_RETR",
                "AUTH_REJECT",
                "TLS",
                "WRITE_ROUNDTRIP",
                "ALL"
            ]
        );

        // Privileged tls_port still requires privileged capability even if port >= 1024
        let priv_tls = defaults
            .patch(json!({
                "port": 11110,
                "tls_enabled": true,
                "tls_port": 995
            }))
            .unwrap();
        assert!(priv_tls.needs_privileged_port());

        // Inactive equal tls_port is accepted when tls_enabled=false
        let inactive_eq = defaults
            .patch(json!({
                "port": 11110,
                "tls_enabled": false,
                "tls_port": 11110
            }))
            .unwrap();
        assert_eq!(inactive_eq.port, 11110);

        for bad in [
            json!({}),
            json!({"bind_ip": "224.0.0.1"}),
            json!({"bind_ip": "255.255.255.255"}),
            json!({"bind_ip": " 127.0.0.1 "}),
            json!({"port": 0}),
            json!({"tls_port": 0}),
            json!({"tls_enabled": true, "port": 11110, "tls_port": 11110}),
            json!({"username": ""}),
            json!({"username": "."}),
            json!({"username": ".."}),
            json!({"username": "-user"}),
            json!({"username": "_user"}),
            json!({"username": ".hidden"}),
            json!({"username": "bad:user"}),
            json!({"username": "bad user"}),
            json!({"password": ""}),
            json!({"password": "bad:pass"}),
            json!({"password": "bad\tpass"}),
            json!({"max_connections": 0}),
            json!({"max_connections": 129}),
            json!({"port": null}),
            json!({"unknown": true}),
        ] {
            assert!(defaults.patch(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn connection_never_exposes_password_and_secret_checker_avoids_false_positives() {
        let mut cfg = MailConfig::default_for(&SAMPLE_SPEC);
        cfg.password = "SuperSecretMail99".into();
        let conn = connection(&SAMPLE_SPEC, &cfg);
        assert!(
            !serde_json::to_string(&conn)
                .unwrap()
                .contains("SuperSecretMail99")
        );

        let realistic_pop_and_imap = json!({
            "passed": true,
            "scope": "mail",
            "checks": [
                {
                    "name": "BANNER_LOGIN/pop3-auth-and-stat",
                    "request": {"command": "CAPA/USER/PASS/STAT/QUIT", "host": "127.0.0.1", "port": 110, "username": "labmail"},
                    "response": {
                        "banner": "+OK Dovecot Protocol Target Lab ready.",
                        "capabilities": ["CAPA", "STLS", "TOP", "UIDL", "USER"],
                        "user_reply": "+OK",
                        "authenticated": true,
                        "stat_messages": 2,
                        "quit_reply": "+OK Logging out."
                    }
                },
                {
                    "name": "LIST_RETR/pop3-list-uidl-top-retr",
                    "request": {"command": "LIST/UIDL/TOP/RETR", "host": "127.0.0.1", "port": 110, "username": "labmail"},
                    "response": {
                        "list_count": 2,
                        "retrieved_subjects": [
                            "Subject: Protocol Target Lab Welcome (Message 1)",
                            "Subject: Protocol Target Lab Status (Message 2)"
                        ]
                    }
                },
                {
                    "name": "TLS/pop3-explicit-stls",
                    "request": {"mode": "STLS", "host": "127.0.0.1", "port": 110, "server_name": "protocol-target-lab.test"},
                    "response": {
                        "mode": "STLS",
                        "stls_reply": "+OK Begin TLS negotiation now.",
                        "tls_version": "TLSv1.3",
                        "verified_server_name": "protocol-target-lab.test"
                    }
                },
                {
                    "name": "WRITE_ROUNDTRIP/pop3-dele-rset",
                    "request": {"command": "DELE 1 / STAT / RSET / QUIT", "host": "127.0.0.1", "port": 11110},
                    "response": {
                        "dele_reply": "+OK Marked to be deleted.",
                        "rset_reply": "+OK"
                    }
                },
                {
                    "name": "BANNER_LOGIN/imap-capability-login-noop",
                    "request": {"command": "CAPABILITY/LOGIN/NOOP/LOGOUT", "host": "127.0.0.1", "port": 143, "username": "labmail"},
                    "response": {
                        "banner": "* OK [CAPABILITY IMAP4rev1 STARTTLS AUTH=PLAIN] Dovecot Protocol Target Lab ready.",
                        "capabilities": ["AUTH=PLAIN", "IMAP4REV1", "STARTTLS"],
                        "authenticated": true,
                        "noop_status": "OK",
                        "logout_status": "BYE"
                    }
                },
                {
                    "name": "AUTH_REJECT/pop3-invalid-password",
                    "request": {"command": "USER/PASS(invalid)", "username": "labmail", "expect": "-ERR"},
                    "response": {"rejected": true, "reply": "-ERR [AUTH] Authentication failed."}
                }
            ]
        });
        assert!(require_no_secret_leak(&cfg, &realistic_pop_and_imap).is_ok());

        // Valid passwords matching protocol/structural tokens must not trigger false positives
        for valid_pw in [
            "imap", "pop3", "ok", "OK", "1", "true", "host", "Dovecot", "labmail",
        ] {
            let structural_pw = MailConfig {
                password: valid_pw.into(),
                ..cfg.clone()
            };
            assert!(
                require_no_secret_leak(&structural_pw, &realistic_pop_and_imap).is_ok(),
                "false positive on valid password '{valid_pw}'"
            );
        }

        // Real leak in response text, error field, or password key MUST fail
        let leaked_val = json!({
            "passed": true,
            "checks": [{
                "name": "AUTH_REJECT",
                "response": {"reply": "-ERR bad SuperSecretMail99"}
            }]
        });
        assert!(require_no_secret_leak(&cfg, &leaked_val).is_err());

        let leaked_err = json!({
            "passed": false,
            "error": "login failed using SuperSecretMail99"
        });
        assert!(require_no_secret_leak(&cfg, &leaked_err).is_err());

        let leaked_key = json!({
            "passed": true,
            "checks": [{"request": {"password": "[REDACTED]"}}]
        });
        assert!(require_no_secret_leak(&cfg, &leaked_key).is_err());
    }
}
