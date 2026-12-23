pub mod runtime;
pub mod verification;
use crate::framework::registry::Manifest;
use crate::framework::registry::{Entry, Kind, ProtocolRoleModule};
use crate::{api::ApiError, manager::Shared};
use serde_json::{Value, json};
use std::sync::LazyLock;

static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::parse(include_str!(
        "../../../../../protocols/http/http_server/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/http/http_server/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "http_server",
        protocol: "http",
        role: Kind::Service,
        name: "HTTP Server",
    },
    page: "http_server",
    service: Some(|| {
        crate::model::Instance::new("http-demo".into(), config::HttpConfig::default())
    }),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(schema),
    invoke: managed::invoke_managed_role,
    describe,
};
pub mod config;
use crate::shared::managed::{self, ManagedConfig};
impl ManagedConfig for config::HttpConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;
    fn validate(&self) -> anyhow::Result<()> {
        config::HttpConfig::validate(self)
    }
    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::HttpConfig::patch(self, value)
    }
    fn connection(&self) -> Value {
        connection(self)
    }
    fn verification(&self) -> Value {
        verification()
    }
    fn matches_resource(&self, value: &Value) -> bool {
        runtime::matches_resource(self, value)
    }
    fn service_args(&self, image: String, args: &mut Vec<String>) -> anyhow::Result<()> {
        runtime::service_args(self, image, args);
        Ok(())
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
    let mut d = managed::details(data, MODULE.entry, image_error);
    d["implementation"] = json!("controlled responder");
    d["supported_methods"] = json!(config::HTTP_METHODS);
    d
}
fn schema() -> Value {
    json!({
        "type":"object",
        "additionalProperties":false,
        "supported_methods":config::HTTP_METHODS,
        "default":config::HttpConfig::default(),
        "properties":{
            "bind_ip":{"type":"string","format":"ipv4","default":"0.0.0.0"},
            "port":{"type":"integer","minimum":1,"maximum":65535,"default":18090},
            "response_length":{"type":"integer","minimum":0,"maximum":config::MAX_RESPONSE_LENGTH,"default":64},
            "response_mode":{"type":"string","enum":["fixed","random"],"default":"fixed"},
            "tls_enabled":{"type":"boolean","default":false}
        },
        "required":["bind_ip","port","response_length","response_mode"]
    })
}
pub(crate) fn describe(
    manager: Shared,
    entry: crate::protocols::Entry,
) -> futures_util::future::BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(managed::describe(
        manager,
        entry,
        json!({"response_length":128}),
        json!({"method":"ALL","path":"/ok"}),
    ))
}
pub fn verification() -> Value {
    let mut cases = config::HTTP_METHODS
        .iter()
        .map(|method| method.to_string())
        .collect::<Vec<_>>();
    cases.push("ALL".into());
    json!({"cases":cases,"paths":verification::PATHS})
}
pub fn connection(config: &config::HttpConfig) -> Value {
    let host = if config.bind_ip == "0.0.0.0" {
        "<target-ip>"
    } else {
        config.bind_ip.as_str()
    };
    let scheme = if config.tls_enabled { "https" } else { "http" };
    let url = format!("{scheme}://{host}:{}", config.port);
    let trust = if config.tls_enabled {
        format!(
            "--cacert lab.crt --resolve protocol-target-lab.test:{}:{host} ",
            config.port
        )
    } else {
        String::new()
    };
    let client_url = if config.tls_enabled {
        format!("https://protocol-target-lab.test:{}", config.port)
    } else {
        url.clone()
    };
    json!({
        "base_url":url,
        "tls_enabled":config.tls_enabled,
        "certificate_url":"/api/tls/lab.crt",
        "tls_server_name":"protocol-target-lab.test",
        "paths":verification::PATHS,
        "commands":[
            format!("curl --noproxy '*' {trust}'{client_url}/ok'"),
            format!("curl --noproxy '*' {trust}-I '{client_url}/ok'"),
            format!("curl --noproxy '*' {trust}--data-binary 'sample' '{client_url}/ok'"),
            "plabctl invoke http_server --input verification.json"
        ]
    })
}

#[cfg(test)]
mod persistence {
    use super::MODULE;
    use crate::storage::{load, save, tests::Fixture};
    #[test]
    fn draft_and_successful_snapshot_remain_separate_after_reload() {
        let f = Fixture::new();
        let s = f.settings();
        let mut d = load(&s).unwrap();
        let i = d
            .instances
            .iter_mut()
            .find(|i| i.role_id == MODULE.entry.role_id)
            .unwrap();
        i.enabled = true;
        i.applied_config = Some(i.config.clone());
        if let crate::model::ProtocolConfig::Http(c) = &mut i.config {
            c.response_length = 128;
        }
        save(&s.config, &d).unwrap();
        let loaded = load(&s).unwrap();
        let saved = loaded
            .instances
            .iter()
            .find(|i| i.role_id == MODULE.entry.role_id)
            .unwrap();
        assert!(saved.enabled);
        let crate::model::ProtocolConfig::Http(applied) = saved.applied_config.as_ref().unwrap()
        else {
            panic!("unexpected applied role");
        };
        let crate::model::ProtocolConfig::Http(config) = &saved.config else {
            panic!("unexpected saved role");
        };
        assert_eq!(applied.response_length, 64);
        assert_eq!(config.response_length, 128);
    }
    #[test]
    fn fixed_workspace_preserves_saved_and_applied_snapshots_on_reload() {
        let f = Fixture::new();
        let s = f.settings();
        let mut d = load(&s).unwrap();
        let i = d
            .instances
            .iter_mut()
            .find(|i| i.role_id == MODULE.entry.role_id)
            .unwrap();
        i.id = "custom-http".into();
        let applied_hash = i.config.fingerprint();
        i.applied_config = Some(i.config.clone());
        i.config = i
            .config
            .patch(serde_json::json!({"response_length":128}))
            .unwrap();
        let saved_hash = i.config.fingerprint();
        i.enabled = true;
        save(&s.config, &d).unwrap();
        let loaded = load(&s).unwrap();
        let saved = loaded
            .instances
            .iter()
            .find(|i| i.role_id == MODULE.entry.role_id)
            .unwrap();
        assert_eq!(loaded.schema_version, crate::model::DOCUMENT_VERSION);
        assert_eq!(saved.role_id, "http_server");
        let bytes = std::fs::read(&s.config).unwrap();
        assert_eq!(
            load(&s).unwrap().schema_version,
            crate::model::DOCUMENT_VERSION
        );
        assert_eq!(
            loaded.instances.len(),
            crate::model::Document::new().instances.len()
        );
        assert_eq!(saved.id, "custom-http");
        assert!(saved.enabled);
        assert_eq!(saved.status, "checking");
        assert_eq!(saved.config.fingerprint(), saved_hash);
        assert_eq!(
            saved.applied_config.as_ref().unwrap().fingerprint(),
            applied_hash
        );
        assert_eq!(std::fs::read(&s.config).unwrap(), bytes);
    }
}
