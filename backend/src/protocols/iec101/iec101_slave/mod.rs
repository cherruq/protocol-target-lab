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
        "../../../../../protocols/iec101/iec101_slave/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/iec101/iec101_slave/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "iec101_slave",
        protocol: "iec101",
        role: Kind::Service,
        name: "IEC 101 Slave",
    },
    page: "iec101_slave",
    service: Some(|| {
        crate::model::Instance::new("iec101-demo".into(), config::Iec101Config::default())
    }),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke: managed::invoke_managed_role,
    describe,
};

impl ManagedConfig for config::Iec101Config {
    const ROLE_ID: &'static str = MODULE.entry.role_id;
    fn validate(&self) -> anyhow::Result<()> {
        config::Iec101Config::validate(self)
    }
    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::Iec101Config::patch(self, value)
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
    details["implementation"] =
        json!("lib60870-C 2.4.1 native unbalanced dual-channel slave via PTY/TCP");
    details["supported_transports"] = json!(["TCP"]);
    details["wire_profiles"] = json!(["iec101-unbalanced-dual"]);
    details["supported_features"] = json!([
        "UNBALANCED DUAL",
        "RESET_STATUS",
        "CLASS2",
        "GI",
        "STREAM",
        "E5"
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
            "single": {"port": 24741},
            "double": {"port": 24742}
        }),
        json!({"method": "ALL", "path": "dual"}),
    ))
}

pub fn verification(_: &config::Iec101Config) -> Value {
    json!({
        "cases": config::CASES,
        "paths": config::PATHS,
        "path_label": "通道"
    })
}

pub fn connection(config: &config::Iec101Config) -> Value {
    let host = if config.bind_ip == "0.0.0.0" {
        "<target-ip>"
    } else {
        config.bind_ip.as_str()
    };
    json!({
        "host": host,
        "endpoints": {
            "single": format!("tcp://{host}:{}", config.single.port),
            "double": format!("tcp://{host}:{}", config.double.port),
        },
        "ports": {
            "single": config.single.port,
            "double": config.double.port,
        },
        "serial": config.serial,
        "channel_widths": {
            "single": {"link": 1, "cot": 1, "ca": 1, "ioa": 1, "originator_encoded": false},
            "double": {"link": 2, "cot": 2, "ca": 2, "ioa": 3, "originator_encoded": true},
        },
        "test_host_serial_paths": [
            "/run/protocol-target-lab/serial/iec101-a",
            "/run/protocol-target-lab/serial/iec101-b"
        ],
        "commands": [
            "plabctl invoke iec101_slave --input request.json".to_string(),
            format!(
                "sudo python3 -I protocols/iec101/iec101_slave/worker/iec101_serial.py start --host {host} --single-port {} --double-port {}",
                config.single.port, config.double.port
            ),
            "sudo python3 -I protocols/iec101/iec101_slave/worker/iec101_serial.py status".to_string(),
            "sudo python3 -I protocols/iec101/iec101_slave/worker/iec101_serial.py stop".to_string(),
        ],
        "notes": [
            "Both channels are simultaneously available on host-network TCP endpoints; each accepts one active master",
            "The optional local serial helper runs on the test host and exposes stable software PTYs to dialout users; no physical serial timing claim",
            "Stop the serial helper before built-in tests; after target restart run start again to reconnect disconnected channels",
            "Single-channel originator address is not encoded with one-byte COT; fixed serial settings describe software termios"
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
                "single": {
                    "port": 24751,
                    "link_address": 254,
                    "common_address": 254,
                    "single_char_ack": true,
                    "point": {"ioa": 255, "value": false}
                },
                "double": {
                    "port": 24752,
                    "link_address": 65534,
                    "originator_address": 255,
                    "common_address": 65534,
                    "single_char_ack": true,
                    "point": {"ioa": 16777215, "value": false}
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
        let crate::model::ProtocolConfig::Iec101(applied) = saved.applied_config.as_ref().unwrap()
        else {
            panic!("unexpected applied role");
        };
        let crate::model::ProtocolConfig::Iec101(config) = &saved.config else {
            panic!("unexpected saved role");
        };
        assert_eq!(applied.bind_ip, "0.0.0.0");
        assert_eq!(applied.single.port, 24741);
        assert_eq!(applied.double.port, 24742);
        assert!(applied.single.point.value);
        assert_eq!(config.bind_ip, "127.0.0.1");
        assert_eq!(config.single.port, 24751);
        assert_eq!(config.single.link_address, 254);
        assert!(config.single.single_char_ack);
        assert!(!config.single.point.value);
        assert_eq!(config.double.port, 24752);
        assert_eq!(config.double.originator_address, 255);
        assert_eq!(config.double.point.ioa, 16777215);
    }
}
