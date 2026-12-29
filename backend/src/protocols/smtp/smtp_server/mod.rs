pub mod config;
pub mod runtime;
pub mod verification;

use crate::framework::registry::{Entry, Kind, Manifest, ProtocolRoleModule};
use crate::shared::managed::{self, ManagedConfig};
use crate::{api::ApiError, manager::Shared};
use serde_json::{Value, json};
use std::sync::LazyLock;

static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::parse(include_str!(
        "../../../../../protocols/smtp/smtp_server/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/smtp/smtp_server/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "smtp_server",
        protocol: "smtp",
        role: Kind::Service,
        name: "SMTP Server",
    },
    page: "smtp_server",
    service: Some(|| {
        crate::model::Instance::new("smtp-demo".into(), config::SmtpConfig::default())
    }),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke: managed::invoke_managed_role,
    describe,
};

impl ManagedConfig for config::SmtpConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;
    fn validate(&self) -> anyhow::Result<()> {
        config::SmtpConfig::validate(self)
    }
    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::SmtpConfig::patch(self, value)
    }
    fn connection(&self) -> Value {
        connection(self)
    }
    fn verification(&self) -> Value {
        verification(self)
    }
    fn matches_resource(&self, value: &Value) -> bool {
        runtime::matches_resource(self, value)
    }
    fn service_args(&self, image: String, args: &mut Vec<String>) -> anyhow::Result<()> {
        runtime::service_args(self, image, args)
    }
    fn probe<'a>(
        &'a self,
        deployment: &'a str,
        instance: &'a str,
        source_id: &'a str,
    ) -> futures_util::future::BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::probe(self, deployment, instance, source_id))
    }
    fn check_candidate<'a>(
        &'a self,
        own: Option<&'a Self>,
        own_id: Option<&'a str>,
    ) -> futures_util::future::BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::preflight(self, own, own_id))
    }
}

fn details(
    _: &crate::manager::Manager,
    data: &crate::manager::Data,
    image_error: Option<&str>,
) -> Value {
    let mut details = managed::details(data, MODULE.entry, image_error);
    details["supported_transports"] = json!(["TCP", "STARTTLS"]);
    details["auth_modes"] = json!(["none", "optional", "required"]);
    details["auth_mechanisms"] = json!(["PLAIN", "LOGIN"]);
    details["response_modes"] = json!(["accept", "reject_rcpt", "tempfail_data"]);
    details
}

pub(crate) fn describe(
    manager: Shared,
    entry: crate::protocols::Entry,
) -> futures_util::future::BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(managed::describe(
        manager,
        entry,
        json!({"port": 2525, "auth_mode": "optional", "response_mode": "accept"}),
        json!({"method": "ALL", "path": config::PATH}),
    ))
}

pub fn verification(config: &config::SmtpConfig) -> Value {
    json!({
        "cases": config.cases(),
        "paths": [config::PATH],
        "path_label": "会话"
    })
}

pub fn connection(config: &config::SmtpConfig) -> Value {
    let host = if config.bind_ip == "0.0.0.0" {
        "<target-ip>"
    } else {
        config.bind_ip.as_str()
    };
    let base_url = format!("smtp://{host}:{}", config.port);
    let mut commands = vec![
        format!("nc -nv {host} {}", config.port),
        "plabctl invoke smtp_server --input request.json".into(),
    ];
    let mut notes = vec![
        format!(
            "SMTP banner & EHLO hostname: {} (max_message_bytes={}, max_connections={})",
            config.hostname, config.max_message_bytes, config.max_connections
        ),
        format!(
            "Active response_mode={} (bounded in-memory sink; no disk writes or outbound relay)",
            config.response_mode.as_str()
        ),
    ];
    if config.starttls_enabled {
        commands.push(format!(
            "openssl s_client -starttls smtp -connect {host}:{} -CAfile shared/tls/lab.crt -verify_hostname protocol-target-lab.test",
            config.port
        ));
        notes.push(
            "STARTTLS enabled (TLS 1.2+) using repository shared lab TLS certificate (CN/SAN: protocol-target-lab.test)".into(),
        );
    }
    if config.auth_mode.enabled() {
        notes.push(format!(
            "AUTH PLAIN/LOGIN enabled (auth_mode={}, username={}, password redacted)",
            config.auth_mode.as_str(),
            config.username
        ));
    } else {
        notes.push("AUTH disabled (auth_mode=none)".into());
    }
    json!({
        "base_url": base_url,
        "host": host,
        "port": config.port,
        "hostname": config.hostname,
        "starttls_enabled": config.starttls_enabled,
        "auth_mode": config.auth_mode,
        "username": if config.auth_mode.enabled() { Some(&config.username) } else { None },
        "response_mode": config.response_mode,
        "commands": commands,
        "notes": notes
    })
}

#[cfg(test)]
mod persistence {
    use super::MODULE;
    use crate::storage::{load, save, tests::Fixture};

    #[test]
    fn draft_and_successful_snapshot_remain_separate_after_reload() {
        let fixture = Fixture::new();
        let settings = fixture.settings();
        let mut doc = load(&settings).unwrap();
        let instance = doc
            .instances
            .iter_mut()
            .find(|item| item.role_id == MODULE.entry.role_id)
            .unwrap();
        instance.enabled = true;
        instance.applied_config = Some(instance.config.clone());
        instance.config = instance
            .config
            .patch(serde_json::json!({
                "port": 2525,
                "starttls_enabled": false,
                "auth_mode": "required",
                "response_mode": "reject_rcpt"
            }))
            .unwrap();
        save(&settings.config, &doc).unwrap();
        let loaded = load(&settings).unwrap();
        let saved = loaded
            .instances
            .iter()
            .find(|item| item.role_id == MODULE.entry.role_id)
            .unwrap();
        assert!(saved.enabled);
        let crate::model::ProtocolConfig::Smtp(applied) = saved.applied_config.as_ref().unwrap()
        else {
            panic!("unexpected applied role");
        };
        let crate::model::ProtocolConfig::Smtp(config) = &saved.config else {
            panic!("unexpected saved role");
        };
        assert_eq!(applied.port, 25);
        assert!(applied.starttls_enabled);
        assert_eq!(applied.auth_mode, super::config::AuthMode::None);
        assert_eq!(applied.response_mode, super::config::ResponseMode::Accept);
        assert_eq!(config.port, 2525);
        assert!(!config.starttls_enabled);
        assert_eq!(config.auth_mode, super::config::AuthMode::Required);
        assert_eq!(
            config.response_mode,
            super::config::ResponseMode::RejectRcpt
        );
    }
}
