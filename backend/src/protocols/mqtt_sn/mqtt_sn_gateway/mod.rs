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
        "../../../../../protocols/mqtt_sn/mqtt_sn_gateway/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/mqtt_sn/mqtt_sn_gateway/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "mqtt_sn_gateway",
        protocol: "mqtt_sn",
        role: Kind::Service,
        name: "MQTT-SN Gateway",
    },
    page: "mqtt_sn_gateway",
    service: Some(|| {
        crate::model::Instance::new("mqtt-sn-demo".into(), config::MqttSnConfig::default())
    }),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke: managed::invoke_managed_role,
    describe,
};

impl ManagedConfig for config::MqttSnConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;
    fn validate(&self) -> anyhow::Result<()> {
        config::MqttSnConfig::validate(self)
    }
    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::MqttSnConfig::patch(self, value)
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
    details["implementation"] = json!(
        "Eclipse Paho MQTT-SN Gateway 1.5.1 + project capacity guard; private Mosquitto 2.0.18"
    );
    details["supported_transports"] = json!(["UDP"]);
    details["validated_qos"] = json!([1]);
    details["validated_features"] = json!([
        "CONNECT/reconnect",
        "REGISTER/PUBLISH",
        "predefined topics",
        "multicast GWINFO",
        "independent MQTT broker delivery"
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
            "port": 1884,
            "discovery_port": 1885,
            "gateway_id": 1,
            "broker_port": 28897
        }),
        json!({"method": "ALL", "path": config::PATH}),
    ))
}

pub fn verification(_: &config::MqttSnConfig) -> Value {
    json!({
        "cases": config::CASES,
        "paths": [config::PATH],
        "path_label": "主题命名空间"
    })
}

pub fn connection(config: &config::MqttSnConfig) -> Value {
    let host = if config.bind_ip == "0.0.0.0" {
        "<target-ip>"
    } else {
        config.bind_ip.as_str()
    };
    json!({
        "base_url": format!("mqtt-sn://{host}:{}", config.port),
        "host": host,
        "port": config.port,
        "discovery_group": config.discovery_group,
        "discovery_port": config.discovery_port,
        "gateway_id": config.gateway_id,
        "broker": {
            "host": config.broker_host,
            "port": config.broker_port,
            "scope": "private loopback on the target host"
        },
        "commands": [
            "plabctl invoke mqtt_sn_gateway --input request.json"
        ],
        "notes": [
            "Gateway binds all IPv4 host interfaces (0.0.0.0) under host networking",
            "Discovery replies are native multicast from the gateway UDP port, not unicast replies to the request socket",
            "Client tests run on the manager host and independently observe real delivery at the private loopback broker",
            "Only QoS 1 is validated by this role; predefined topics are restricted to visible ASCII",
            "plab-sn-normal and plab-sn-predef client IDs and their short prefixes are reserved for built-in tests"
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
                "port": 18840,
                "discovery_port": 18841,
                "gateway_id": 42,
                "broker_port": 28899,
                "predefined_topics": [
                    {"topic_id": 10, "topic": "plab/updated"}
                ]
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
        let crate::model::ProtocolConfig::MqttSn(applied) = saved.applied_config.as_ref().unwrap()
        else {
            panic!("unexpected applied role");
        };
        let crate::model::ProtocolConfig::MqttSn(config) = &saved.config else {
            panic!("unexpected saved role");
        };
        assert_eq!(applied.port, 1884);
        assert_eq!(applied.gateway_id, 1);
        assert_eq!(applied.broker_port, 28897);
        assert_eq!(config.port, 18840);
        assert_eq!(config.discovery_port, 18841);
        assert_eq!(config.gateway_id, 42);
        assert_eq!(config.broker_port, 28899);
        assert_eq!(config.predefined_topics[0].topic, "plab/updated");
    }
}
