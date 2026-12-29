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
        "../../../../../protocols/ftp/ftp_server/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/ftp/ftp_server/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "ftp_server",
        protocol: "ftp",
        role: Kind::Service,
        name: "FTP Server",
    },
    page: "ftp_server",
    service: Some(|| crate::model::Instance::new("ftp-demo".into(), config::FtpConfig::default())),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke: managed::invoke_managed_role,
    describe,
};

impl ManagedConfig for config::FtpConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;
    fn validate(&self) -> anyhow::Result<()> {
        config::FtpConfig::validate(self)
    }
    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::FtpConfig::patch(self, value)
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
    details["supported_transports"] = json!(["TCP", "PASV"]);
    details["fixtures"] = json!(["README.txt", "sample.bin", "pub/hello.txt"]);
    details
}

pub(crate) fn describe(
    manager: Shared,
    entry: crate::protocols::Entry,
) -> futures_util::future::BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(managed::describe(
        manager,
        entry,
        json!({"port": 2121, "anonymous_enabled": true, "allow_write": false}),
        json!({"method": "ALL", "path": config::PATH}),
    ))
}

pub fn verification(config: &config::FtpConfig) -> Value {
    json!({
        "cases": config.cases(),
        "paths": [config::PATH],
        "path_label": "会话"
    })
}

pub fn connection(config: &config::FtpConfig) -> Value {
    let host = if config.bind_ip == "0.0.0.0" {
        "<target-ip>"
    } else {
        config.bind_ip.as_str()
    };
    let base_url = format!("ftp://{host}:{}", config.port);
    let mut commands = vec![
        format!(
            "curl -sS --user {}:<password> {base_url}/README.txt",
            config.username
        ),
        "plabctl invoke ftp_server --input request.json".into(),
    ];
    if config.anonymous_enabled {
        commands.push(format!("curl -sS {base_url}/README.txt"));
    }
    let mut notes = vec![
        format!(
            "FTP control port {} with PASV data range {}-{} (max_connections={}, max_file_bytes={})",
            config.port,
            config.passive_port_start,
            config.passive_port_end,
            config.max_connections,
            config.max_file_bytes
        ),
        format!(
            "Authenticated user: {} (password redacted; permissions={})",
            config.username,
            if config.allow_write {
                "read/write in isolated temp root"
            } else {
                "read-only"
            }
        ),
        if config.anonymous_enabled {
            "Anonymous login enabled (read-only over seeded fixtures README.txt, sample.bin, pub/hello.txt)".into()
        } else {
            "Anonymous login disabled (530 rejected)".into()
        },
    ];
    if !config.masquerade_address.is_empty() {
        notes.push(format!(
            "PASV masquerade_address set to {} for NAT/remote clients",
            config.masquerade_address
        ));
    }
    json!({
        "base_url": base_url,
        "host": host,
        "port": config.port,
        "passive_port_start": config.passive_port_start,
        "passive_port_end": config.passive_port_end,
        "masquerade_address": if config.masquerade_address.is_empty() {
            None
        } else {
            Some(&config.masquerade_address)
        },
        "banner": config.banner,
        "anonymous_enabled": config.anonymous_enabled,
        "allow_write": config.allow_write,
        "username": config.username,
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
                "port": 2121,
                "passive_port_start": 21200,
                "passive_port_end": 21210,
                "masquerade_address": "198.51.100.10",
                "anonymous_enabled": false,
                "allow_write": true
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
        let crate::model::ProtocolConfig::Ftp(applied) = saved.applied_config.as_ref().unwrap()
        else {
            panic!("unexpected applied role");
        };
        let crate::model::ProtocolConfig::Ftp(config) = &saved.config else {
            panic!("unexpected saved role");
        };
        assert_eq!(applied.port, 21);
        assert!(applied.anonymous_enabled);
        assert!(!applied.allow_write);
        assert_eq!(config.port, 2121);
        assert_eq!(config.passive_port_start, 21200);
        assert_eq!(config.passive_port_end, 21210);
        assert_eq!(config.masquerade_address, "198.51.100.10");
        assert!(!config.anonymous_enabled);
        assert!(config.allow_write);
    }
}
