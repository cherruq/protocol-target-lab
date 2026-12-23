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
        "../../../../../protocols/dlt645/dlt645_meter/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/dlt645/dlt645_meter/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "dlt645_meter",
        protocol: "dlt645",
        role: Kind::Service,
        name: "DL/T645 Meter",
    },
    page: "dlt645_meter",
    service: Some(|| {
        crate::model::Instance::new("dlt645-demo".into(), config::Dlt645Config::default())
    }),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke: managed::invoke_managed_role,
    describe,
};

impl ManagedConfig for config::Dlt645Config {
    const ROLE_ID: &'static str = MODULE.entry.role_id;
    fn validate(&self) -> anyhow::Result<()> {
        config::Dlt645Config::validate(self)
    }
    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::Dlt645Config::patch(self, value)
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
    details["implementation"] = json!("software DL/T645-2007 meter over TCP byte stream");
    details["supported_transports"] = json!(["TCP"]);
    details["wire_profiles"] = json!(["dlt645-2007-tcp"]);
    details["software_function_classes"] = json!([
        "11",
        "13",
        "14",
        "15",
        "16",
        "08",
        "17",
        "18",
        "19",
        "1A",
        "1C",
        "1D",
        "03 reject/fixture"
    ]);
    details["crypto_verified"] = json!(false);
    details
}

pub(crate) fn describe(
    manager: Shared,
    entry: crate::protocols::Entry,
) -> futures_util::future::BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(managed::describe(
        manager,
        entry,
        json!({"period_minutes": 15}),
        json!({"method": "ALL", "path": config::PATH}),
    ))
}

pub fn verification(config: &config::Dlt645Config) -> Value {
    json!({
        "cases": config.cases(),
        "paths": [config::PATH],
        "path_label": "电表"
    })
}

pub fn connection(config: &config::Dlt645Config) -> Value {
    let host = if config.bind_ip == "0.0.0.0" {
        "<target-ip>"
    } else {
        config.bind_ip.as_str()
    };
    json!({
        "base_url": format!("tcp://{host}:{}", config.port),
        "host": host,
        "port": config.port,
        "wire_profile": config.wire_profile,
        "startup_meter_address": config.meter_address,
        "commands": [
            "plabctl invoke dlt645_meter --input request.json"
        ],
        "notes": [
            "DL/T645-2007 finite software meter carried as a TCP byte stream; no physical serial or ESAM claim",
            "Startup address/energy/period can differ from current runtime after legitimate wire commands",
            "ALL covers readonly core; optional WRITE_PERIOD restores its observed current value; irreversible state operations are outside ALL",
            "Programming key is a simulated per-command condition; fixed public software passwords initialize to three zero bytes; security fixture is transport only"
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
                "period_minutes": 45,
                "programming_key_enabled": true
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
        let crate::model::ProtocolConfig::Dlt645(applied) = saved.applied_config.as_ref().unwrap()
        else {
            panic!("unexpected applied role");
        };
        let crate::model::ProtocolConfig::Dlt645(config) = &saved.config else {
            panic!("unexpected saved role");
        };
        assert_eq!(applied.period_minutes, 30);
        assert!(!applied.programming_key_enabled);
        assert_eq!(config.period_minutes, 45);
        assert!(config.programming_key_enabled);
    }
}
