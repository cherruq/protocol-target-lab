use super::common::{
    config::{MailConfig, MailSpec},
    runtime, verification,
};
use crate::{
    api::ApiError,
    framework::registry::{Entry, Kind, Manifest, ProtocolRoleModule},
    manager::Shared,
    model::ProtocolConfig,
    shared::managed::{self, ManagedConfig, ManagedVerification},
    testing::TestRun,
};
use anyhow::Result;
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::LazyLock;

static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::parse(include_str!(
        "../../../../../protocols/mail/pop_server/manifest.json"
    ))
});

pub const SPEC: MailSpec = MailSpec {
    role_id: "pop_server",
    display_name: "POP3 Server",
    instance_id: "pop-demo",
    profile: "pop3",
    rfc_label: "RFC 1939 POP3",
    default_port: 110,
    default_tls_port: 995,
    scheme: "pop3",
    tls_scheme: "pop3s",
    starttls_command: "STLS",
    list_case: "LIST_RETR",
    path: "pop3",
    worker_entry: "run_pop_server.py",
    example_port: 11110,
    example_tls_port: 11995,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PopConfig(pub MailConfig);

impl Default for PopConfig {
    fn default() -> Self {
        Self(MailConfig::default_for(&SPEC))
    }
}

pub struct PopVerification;

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/mail/pop_server/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "pop_server",
        protocol: "mail",
        role: Kind::Service,
        name: "POP3 Server",
    },
    page: "pop_server",
    service: Some(|| crate::model::Instance::new(SPEC.instance_id.into(), PopConfig::default())),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(|_, data, image_error| {
        super::common::config::details(&SPEC, data, MODULE.entry, image_error)
    }),
    schema: Some(|| super::common::config::schema(&SPEC)),
    invoke: managed::invoke_managed_role,
    describe,
};

fn describe(manager: Shared, entry: Entry) -> BoxFuture<'static, Result<Value, ApiError>> {
    super::common::config::describe(&SPEC, manager, entry)
}

impl ManagedConfig for PopConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;
    fn validate(&self) -> Result<()> {
        self.0.validate()
    }
    fn patch(&self, value: Value) -> Result<Self> {
        Ok(Self(self.0.patch(value)?))
    }
    fn connection(&self) -> Value {
        super::common::config::connection(&SPEC, &self.0)
    }
    fn verification(&self) -> Value {
        super::common::config::verification(&SPEC, &self.0)
    }
    fn matches_resource(&self, value: &Value) -> bool {
        runtime::matches_resource(&self.0, value)
    }
    fn service_args(&self, image: String, args: &mut Vec<String>) -> Result<()> {
        runtime::service_args(&SPEC, &self.0, image, args)
    }
    fn probe<'a>(
        &'a self,
        deployment: &'a str,
        instance: &'a str,
        source_id: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(runtime::probe(
            &SPEC,
            &self.0,
            ProtocolConfig::from(self.clone()),
            deployment,
            instance,
            source_id,
        ))
    }
    fn check_candidate<'a>(
        &'a self,
        own: Option<&'a Self>,
        own_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(runtime::preflight(
            &self.0,
            own.map(|cfg| ProtocolConfig::from(cfg.clone())),
            own_id,
        ))
    }
}

impl ManagedVerification for PopVerification {
    type Config = PopConfig;
    const LIMITS: (u64, u64) = verification::LIMITS;

    fn validate(config: &Self::Config, request: &Value) -> Result<()> {
        verification::validate(&SPEC, &config.0, request)
    }
    fn preflight<'a>(
        _: &'a Self::Config,
        _: &'a Value,
        metadata: &'a Value,
        resource: &'a Value,
        _: &'a str,
        _: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { verification::preflight(metadata, resource) })
    }
    fn prepare<'a>(
        config: &'a Self::Config,
        run: &'a TestRun,
        _: &'a str,
        image: &'a str,
        args: &'a mut Vec<String>,
    ) -> BoxFuture<'a, Result<Self>> {
        Box::pin(async move {
            verification::prepare(&SPEC, &config.0, run, image, args)?;
            Ok(Self)
        })
    }
    fn confirm<'a>(
        self,
        config: &'a Self::Config,
        _: &'a TestRun,
        _: &'a str,
        _: &'a [Value],
        report: &'a mut Value,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            verification::confirm(&config.0, report);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{load, save, tests::Fixture};
    use serde_json::json;

    #[test]
    fn draft_and_applied_snapshot_persist_separately() {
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
            .patch(json!({
                "port": 11110,
                "tls_enabled": true,
                "tls_port": 11995,
                "allow_mailbox_write": true,
                "max_connections": 64
            }))
            .unwrap();
        save(&settings.config, &doc).unwrap();
        let loaded = load(&settings).unwrap();
        let saved = loaded
            .instances
            .iter()
            .find(|item| item.role_id == MODULE.entry.role_id)
            .unwrap();
        let ProtocolConfig::Pop(applied) = saved.applied_config.as_ref().unwrap() else {
            panic!("unexpected applied role");
        };
        let ProtocolConfig::Pop(config) = &saved.config else {
            panic!("unexpected saved role");
        };
        assert_eq!(applied.0.port, 110);
        assert!(!applied.0.tls_enabled);
        assert_eq!(config.0.port, 11110);
        assert!(config.0.tls_enabled);
        assert_eq!(config.0.tls_port, 11995);
        assert!(config.0.allow_mailbox_write);
        assert_eq!(config.0.max_connections, 64);
    }

    #[test]
    fn verification_prepare_hardens_disposable_client_container() {
        let cfg = MailConfig::default_for(&SPEC);
        let run = TestRun {
            id: "run-1".into(),
            instance_id: SPEC.instance_id.into(),
            request: json!({"method": "ALL", "path": SPEC.path}),
            status: "running".into(),
            started_at: 0,
            finished_at: None,
            source_container_id: "src".into(),
            container_name: "plab-test".into(),
            applied_config: ProtocolConfig::from(PopConfig(cfg.clone())),
            progress: None,
            report: None,
            error: None,
            cleanup_complete: false,
        };
        let mut args = Vec::new();
        verification::prepare(&SPEC, &cfg, &run, "img-id", &mut args).unwrap();
        let img_pos = args.iter().position(|a| a == "img-id").unwrap();
        let pre_image = &args[..img_pos];
        assert!(pre_image.windows(2).any(|w| w == ["--cap-drop", "ALL"]));
        assert!(pre_image.windows(2).any(|w| w == ["--ipc", "private"]));
        assert!(pre_image.iter().any(|a| a == "--read-only"));
        assert!(pre_image.windows(2).any(|w| w == ["--user", "65532:65532"]));
    }
}
