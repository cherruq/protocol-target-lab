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
        "../../../../../protocols/telnet/telnet_server/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/telnet/telnet_server/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "telnet_server",
        protocol: "telnet",
        role: Kind::Service,
        name: "Telnet Server",
    },
    page: "telnet_server",
    service: Some(|| {
        crate::model::Instance::new("telnet-demo".into(), config::TelnetConfig::default())
    }),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke: managed::invoke_managed_role,
    describe,
};

impl ManagedConfig for config::TelnetConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;
    fn validate(&self) -> anyhow::Result<()> {
        config::TelnetConfig::validate(self)
    }
    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::TelnetConfig::patch(self, value)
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
        _deployment: &'a str,
        _instance: &'a str,
        _source_id: &'a str,
    ) -> futures_util::future::BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::probe(self))
    }
    fn check_candidate<'a>(
        &'a self,
        own: Option<&'a Self>,
        _own_id: Option<&'a str>,
    ) -> futures_util::future::BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(runtime::preflight(self, own))
    }
}

fn details(
    _: &crate::manager::Manager,
    data: &crate::manager::Data,
    image_error: Option<&str>,
) -> Value {
    let mut details = managed::details(data, MODULE.entry, image_error);
    details["implementation"] = json!("telnetlib3 4.0.3");
    details["supported_transports"] = json!(["TCP"]);
    details["supported_features"] =
        json!(["IAC", "TTYPE", "NAWS", "TSPEED", "XDISPLOC", "NEW_ENVIRON"]);
    details
}

pub(crate) fn describe(
    manager: Shared,
    entry: crate::protocols::Entry,
) -> futures_util::future::BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(managed::describe(
        manager,
        entry,
        json!({"banner": "Protocol Target Lab Telnet", "max_connections": 8}),
        json!({"method": "ALL", "path": config::PATH}),
    ))
}

pub fn verification(_: &config::TelnetConfig) -> Value {
    json!({
        "cases": config::CASES,
        "paths": [config::PATH],
        "path_label": "会话"
    })
}

pub fn connection(config: &config::TelnetConfig) -> Value {
    let host = if config.bind_ip == "0.0.0.0" {
        "<target-ip>"
    } else {
        config.bind_ip.as_str()
    };
    json!({
        "base_url": format!("telnet://{host}:{}", config.port),
        "host": host,
        "port": config.port,
        "commands": [
            format!("telnet {host} {}", config.port),
            "plabctl invoke telnet_server --input request.json"
        ],
        "notes": [
            "Lab commands: ECHO <data>, INFO, CLOSE (CRLF terminated)",
            "Real telnetlib3 4.0.3 option negotiation (IAC/TTYPE/NAWS/TSPEED/XDISPLOC/NEW_ENVIRON); no system login or shell",
            "AYT is explicitly unhandled by telnetlib3 4.0.3; compression is disabled"
        ]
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
                "banner": "Updated Banner",
                "max_connections": 4,
                "max_line_bytes": 1024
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
        let crate::model::ProtocolConfig::Telnet(applied) = saved.applied_config.as_ref().unwrap()
        else {
            panic!("unexpected applied role");
        };
        let crate::model::ProtocolConfig::Telnet(config) = &saved.config else {
            panic!("unexpected saved role");
        };
        assert_eq!(applied.banner, "Protocol Target Lab Telnet");
        assert_eq!(applied.max_connections, 16);
        assert_eq!(applied.max_line_bytes, 4096);
        assert_eq!(config.banner, "Updated Banner");
        assert_eq!(config.max_connections, 4);
        assert_eq!(config.max_line_bytes, 1024);
    }
}
