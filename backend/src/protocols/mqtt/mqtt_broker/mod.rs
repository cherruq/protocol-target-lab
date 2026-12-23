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
        "../../../../../protocols/mqtt/mqtt_broker/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/mqtt/mqtt_broker/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "mqtt_broker",
        protocol: "mqtt",
        role: Kind::Service,
        name: "MQTT Broker",
    },
    page: "mqtt_broker",
    service: Some(|| {
        crate::model::Instance::new("mqtt-demo".into(), config::MqttConfig::default())
    }),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke: managed::invoke_managed_role,
    describe,
};

impl ManagedConfig for config::MqttConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;
    fn validate(&self) -> anyhow::Result<()> {
        config::MqttConfig::validate(self)
    }
    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::MqttConfig::patch(self, value)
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
    details["implementation"] = json!("Mosquitto 2.0.18 + packet-size backports");
    details["supported_versions"] = json!(["3.1.1", "5.0"]);
    details["supported_qos"] = json!([0, 1, 2]);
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
            "port": 18883,
            "max_connections": 32,
            "max_packet_size": 1048576
        }),
        json!({"method": "ALL", "path": config::TEST_TOPIC}),
    ))
}

pub fn verification(_: &config::MqttConfig) -> Value {
    json!({
        "cases": config::CASES,
        "paths": [config::TEST_TOPIC],
        "path_label": "主题前缀"
    })
}

pub fn connection(config: &config::MqttConfig) -> Value {
    let host = if config.bind_ip == "0.0.0.0" {
        "<target-ip>"
    } else {
        config.bind_ip.as_str()
    };
    let endpoint = format!("mqtt://{host}:{}", config.port);
    json!({
        "base_url": endpoint,
        "host": host,
        "port": config.port,
        "max_connections": config.max_connections,
        "max_packet_size": config.max_packet_size,
        "versions": ["3.1.1", "5.0"],
        "qos": [0, 1, 2],
        "commands": [
            format!("mosquitto_sub -h {host} -p {} -V mqttv311 -t 'plab/test/#' -q 2 -v", config.port),
            format!("mosquitto_pub -h {host} -p {} -V mqttv5 -t 'plab/test/manual' -q 2 -m 'sample'", config.port),
            "plabctl invoke mqtt_broker --input request.json".to_string()
        ],
        "notes": [
            "Anonymous experimental plain TCP listener; no TLS, authentication, WebSocket, or persistence",
            "Use distinct client IDs; independent publisher/subscriber verification requires max_connections >= 2"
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
                "port": 18884,
                "max_connections": 8,
                "max_packet_size": 256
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
        let crate::model::ProtocolConfig::Mqtt(applied) = saved.applied_config.as_ref().unwrap()
        else {
            panic!("unexpected applied role");
        };
        let crate::model::ProtocolConfig::Mqtt(config) = &saved.config else {
            panic!("unexpected saved role");
        };
        assert_eq!(applied.bind_ip, "0.0.0.0");
        assert_eq!(applied.port, 18883);
        assert_eq!(applied.max_connections, 32);
        assert_eq!(applied.max_packet_size, 1048576);
        assert_eq!(config.bind_ip, "127.0.0.1");
        assert_eq!(config.port, 18884);
        assert_eq!(config.max_connections, 8);
        assert_eq!(config.max_packet_size, 256);
    }
}
