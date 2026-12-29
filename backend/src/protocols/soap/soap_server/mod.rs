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
        "../../../../../protocols/soap/soap_server/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/soap/soap_server/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "soap_server",
        protocol: "soap",
        role: Kind::Service,
        name: "SOAP Server",
    },
    page: "soap_server",
    service: Some(|| {
        crate::model::Instance::new("soap-demo".into(), config::SoapConfig::default())
    }),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke: managed::invoke_managed_role,
    describe,
};

impl ManagedConfig for config::SoapConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;
    fn validate(&self) -> anyhow::Result<()> {
        config::SoapConfig::validate(self)
    }
    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::SoapConfig::patch(self, value)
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
    details["supported_transports"] = json!(["HTTP", "HTTPS"]);
    details["soap_versions"] = json!(["1.1", "1.2", "both"]);
    details["operations"] = json!(["Ping", "Echo", "Add"]);
    details["response_modes"] = json!(["normal", "soap_fault", "http_error", "malformed_xml"]);
    details
}

pub(crate) fn describe(
    manager: Shared,
    entry: crate::protocols::Entry,
) -> futures_util::future::BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(managed::describe(
        manager,
        entry,
        json!({"soap_version": "1.2", "response_mode": "normal"}),
        json!({"method": "ALL", "path": "/soap"}),
    ))
}

pub fn verification(config: &config::SoapConfig) -> Value {
    json!({
        "cases": config.cases(),
        "paths": [config.service_path],
        "path_label": "服务端点"
    })
}

pub fn connection(config: &config::SoapConfig) -> Value {
    let host = if config.bind_ip == "0.0.0.0" {
        "<target-ip>"
    } else {
        config.bind_ip.as_str()
    };
    let endpoint_url = format!("http://{host}:{}{}", config.port, config.service_path);
    let wsdl_url = format!("{endpoint_url}?wsdl");
    let tls_endpoint_url = config
        .tls_enabled
        .then(|| format!("https://{host}:{}{}", config.tls_port, config.service_path));
    let mut commands = vec![
        format!("curl -sS '{wsdl_url}'"),
        "plabctl invoke soap_server --input request.json".into(),
    ];
    let mut notes = vec![
        format!(
            "SOAP 1.1 uses text/xml and SOAP 1.2 uses application/soap+xml (configured soap_version={})",
            config.soap_version.as_str()
        ),
        format!(
            "Active response_mode={} (operations: Ping, Echo, Add; XXE/DOCTYPE rejected)",
            config.response_mode.as_str()
        ),
    ];
    if let Some(ref https_url) = tls_endpoint_url {
        commands.push(format!(
            "curl -sS --cacert shared/tls/lab.crt --resolve protocol-target-lab.test:{}:{host} 'https://protocol-target-lab.test:{}{}?wsdl'",
            config.tls_port, config.tls_port, config.service_path
        ));
        notes.push(format!(
            "HTTPS listener enabled at {https_url} using repository shared lab TLS certificate (CN/SAN: protocol-target-lab.test)"
        ));
    }
    json!({
        "base_url": endpoint_url,
        "wsdl_url": wsdl_url,
        "tls_url": tls_endpoint_url,
        "host": host,
        "port": config.port,
        "tls_enabled": config.tls_enabled,
        "tls_port": if config.tls_enabled { Some(config.tls_port) } else { None },
        "service_path": config.service_path,
        "soap_version": config.soap_version,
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
                "tls_enabled": true,
                "soap_version": "1.2",
                "response_mode": "soap_fault"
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
        let crate::model::ProtocolConfig::Soap(applied) = saved.applied_config.as_ref().unwrap()
        else {
            panic!("unexpected applied role");
        };
        let crate::model::ProtocolConfig::Soap(config) = &saved.config else {
            panic!("unexpected saved role");
        };
        assert!(!applied.tls_enabled);
        assert_eq!(applied.soap_version, super::config::SoapVersion::Both);
        assert_eq!(applied.response_mode, super::config::ResponseMode::Normal);
        assert!(config.tls_enabled);
        assert_eq!(config.soap_version, super::config::SoapVersion::V1_2);
        assert_eq!(config.response_mode, super::config::ResponseMode::SoapFault);
    }
}
