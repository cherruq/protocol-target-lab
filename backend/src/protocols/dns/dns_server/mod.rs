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
        "../../../../../protocols/dns/dns_server/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/dns/dns_server/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "dns_server",
        protocol: "dns",
        role: Kind::Service,
        name: "DNS Server",
    },
    page: "dns_server",
    service: Some(|| crate::model::Instance::new("dns-demo".into(), config::DnsConfig::default())),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke: managed::invoke_managed_role,
    describe,
};

impl ManagedConfig for config::DnsConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;
    fn validate(&self) -> anyhow::Result<()> {
        config::DnsConfig::validate(self)
    }
    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::DnsConfig::patch(self, value)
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
    details["implementation"] = json!("dnsmasq 2.90");
    details["supported_transports"] = json!(["UDP", "TCP", "TLS"]);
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
            "port": 15353,
            "udp_enabled": true,
            "tcp_enabled": true,
            "tls_enabled": true,
            "tls_port": 1853
        }),
        json!({"method": "ALL", "path": "ALL"}),
    ))
}

pub fn verification(config: &config::DnsConfig) -> Value {
    let mut cases = config
        .transports()
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    cases.push("ALL".into());
    let mut paths = vec!["ALL".to_owned()];
    paths.extend(if config.response_profile == "legacy-fixtures" {
        config::fixture_paths(config)
    } else {
        config.names()
    });
    let path_label = if config.response_profile == "legacy-fixtures" {
        "固定场景"
    } else {
        "查询名称"
    };
    json!({
        "cases": cases,
        "paths": paths,
        "path_label": path_label
    })
}

pub fn connection(config: &config::DnsConfig) -> Value {
    let host = if config.bind_ip == "0.0.0.0" {
        "<target-ip>"
    } else {
        config.bind_ip.as_str()
    };
    let record = &config.records[0];
    let mut commands = Vec::new();
    if config.response_profile == "legacy-fixtures" {
        commands.push("plabctl invoke dns_server --input request.json".into());
    } else {
        if config.udp_enabled {
            commands.push(format!(
                "dig @{host} -p {} {} {} +notcp",
                config.port,
                config::canonical_name(&record.name),
                record.record_type
            ));
        }
        if config.tcp_enabled {
            commands.push(format!(
                "dig @{host} -p {} {} {} +tcp",
                config.port,
                config::canonical_name(&record.name),
                record.record_type
            ));
        }
        if config.tls_enabled {
            commands.push(format!(
                "openssl s_client -connect {host}:{} -servername protocol-target-lab.test -CAfile lab.crt -verify_return_error -verify_hostname protocol-target-lab.test",
                config.tls_port
            ));
        }
        commands.push("plabctl invoke dns_server --input request.json".into());
    }
    let base_url = if !config.udp_enabled && !config.tcp_enabled {
        format!("tls://{host}:{}", config.tls_port)
    } else {
        format!("dns://{host}:{}", config.port)
    };
    json!({
        "host": host,
        "port": config.port,
        "tls_port": config.tls_port,
        "tls_enabled": config.tls_enabled,
        "certificate_url": "/api/tls/lab.crt",
        "tls_server_name": "protocol-target-lab.test",
        "response_profile": config.response_profile,
        "fixture_set": config.fixture_set,
        "transports": config.transports(),
        "records": config.records,
        "commands": commands,
        "base_url": base_url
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
                "port": 15453,
                "tls_enabled": true,
                "tls_port": 18530,
                "records": [
                    {"name": "alpha.test", "record_type": "AAAA", "value": "2001:db8::1", "ttl": 120}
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
        let crate::model::ProtocolConfig::Dns(applied) = saved.applied_config.as_ref().unwrap()
        else {
            panic!("unexpected applied role");
        };
        let crate::model::ProtocolConfig::Dns(config) = &saved.config else {
            panic!("unexpected saved role");
        };
        assert_eq!(applied.port, 15353);
        assert!(!applied.tls_enabled);
        assert_eq!(config.port, 15453);
        assert!(config.tls_enabled);
        assert_eq!(config.tls_port, 18530);
        assert_eq!(config.records[0].name, "alpha.test");
    }
}
