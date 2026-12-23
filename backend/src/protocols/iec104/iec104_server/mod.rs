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
        "../../../../../protocols/iec104/iec104_server/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/iec104/iec104_server/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "iec104_server",
        protocol: "iec104",
        role: Kind::Service,
        name: "IEC 104 Server",
    },
    page: "iec104_server",
    service: Some(|| {
        crate::model::Instance::new("iec104-demo".into(), config::Iec104Config::default())
    }),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke: managed::invoke_managed_role,
    describe,
};

impl ManagedConfig for config::Iec104Config {
    const ROLE_ID: &'static str = MODULE.entry.role_id;
    fn validate(&self) -> anyhow::Result<()> {
        config::Iec104Config::validate(self)
    }
    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::Iec104Config::patch(self, value)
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
    details["implementation"] = json!("c104 2.2.1 + incremental TCP framing fix");
    details["supported_features"] = json!([
        "STARTDT",
        "STOPDT",
        "TESTFR",
        "GI",
        "READ",
        "C_SC_NA_1 DIRECT"
    ]);
    details
}

pub(crate) fn describe(
    manager: Shared,
    entry: crate::protocols::Entry,
) -> futures_util::future::BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(managed::describe(
        manager,
        entry,
        json!({
            "port": 2404,
            "max_connections": 16
        }),
        json!({"method": "ALL", "path": config::PATH}),
    ))
}

pub fn verification(_: &config::Iec104Config) -> Value {
    json!({
        "cases": config::CASES,
        "paths": [config::PATH],
        "path_label": "站点"
    })
}

pub fn connection(config: &config::Iec104Config) -> Value {
    let host = if config.bind_ip == "0.0.0.0" {
        "<target-ip>"
    } else {
        config.bind_ip.as_str()
    };
    let endpoint = format!("iec104://{host}:{}", config.port);
    json!({
        "base_url": endpoint,
        "host": host,
        "port": config.port,
        "max_connections": config.max_connections,
        "points": config.points,
        "features": ["STARTDT", "STOPDT", "TESTFR", "GI", "READ", "C_SC_NA_1 DIRECT"],
        "commands": [
            "plabctl invoke iec104_server --input request.json".to_string()
        ],
        "notes": [
            "STARTDT/STOPDT/TESTFR, general interrogation, read, and direct single command over plain TCP (no TLS or authentication)",
            "Command point updates the configured single point in simulated memory only; no physical actuation",
            "Configuration values are startup settings, not live telemetry; COMMAND tests flip and restore the observed current value"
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
                "bind_ip": "127.0.0.1",
                "port": 2405,
                "max_connections": 4,
                "points": {
                    "single": {"ca": 10, "ioa": 11, "value": true},
                    "measured": {"ca": 10, "ioa": 12, "value": 42.25},
                    "command": {"ca": 20, "ioa": 1}
                }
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
        let crate::model::ProtocolConfig::Iec104(applied) = saved.applied_config.as_ref().unwrap()
        else {
            panic!("unexpected applied role");
        };
        let crate::model::ProtocolConfig::Iec104(config) = &saved.config else {
            panic!("unexpected saved role");
        };
        assert_eq!(applied.bind_ip, "0.0.0.0");
        assert_eq!(applied.port, 2404);
        assert_eq!(applied.max_connections, 16);
        assert_eq!(applied.points.single.ca, 1);
        assert!(!applied.points.single.value);
        assert_eq!(config.bind_ip, "127.0.0.1");
        assert_eq!(config.port, 2405);
        assert_eq!(config.max_connections, 4);
        assert_eq!(config.points.single.ca, 10);
        assert!(config.points.single.value);
        assert_eq!(config.points.measured.value, 42.25);
        assert_eq!(config.points.command.ca, 20);
    }
}
