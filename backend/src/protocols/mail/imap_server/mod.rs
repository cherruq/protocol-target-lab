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
        "../../../../../protocols/mail/imap_server/manifest.json"
    ))
});

pub const SPEC: MailSpec = MailSpec {
    role_id: "imap_server",
    display_name: "IMAP Server",
    instance_id: "imap-demo",
    profile: "imap",
    rfc_label: "RFC 3501 IMAP4rev1",
    default_port: 143,
    default_tls_port: 993,
    scheme: "imap",
    tls_scheme: "imaps",
    starttls_command: "STARTTLS",
    list_case: "LIST_FETCH",
    path: "imap",
    worker_entry: "run_imap_server.py",
    example_port: 11143,
    example_tls_port: 11993,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ImapConfig(pub MailConfig);

impl Default for ImapConfig {
    fn default() -> Self {
        Self(MailConfig::default_for(&SPEC))
    }
}

pub struct ImapVerification;

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/mail/imap_server/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "imap_server",
        protocol: "mail",
        role: Kind::Service,
        name: "IMAP Server",
    },
    page: "imap_server",
    service: Some(|| crate::model::Instance::new(SPEC.instance_id.into(), ImapConfig::default())),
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

impl ManagedConfig for ImapConfig {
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

impl ManagedVerification for ImapVerification {
    type Config = ImapConfig;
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
                "port": 11143,
                "tls_enabled": true,
                "tls_port": 11993,
                "allow_mailbox_write": true,
                "max_connections": 48
            }))
            .unwrap();
        save(&settings.config, &doc).unwrap();
        let loaded = load(&settings).unwrap();
        let saved = loaded
            .instances
            .iter()
            .find(|item| item.role_id == MODULE.entry.role_id)
            .unwrap();
        let ProtocolConfig::Imap(applied) = saved.applied_config.as_ref().unwrap() else {
            panic!("unexpected applied role");
        };
        let ProtocolConfig::Imap(config) = &saved.config else {
            panic!("unexpected saved role");
        };
        assert_eq!(applied.0.port, 143);
        assert!(!applied.0.tls_enabled);
        assert_eq!(config.0.port, 11143);
        assert!(config.0.tls_enabled);
        assert_eq!(config.0.tls_port, 11993);
        assert!(config.0.allow_mailbox_write);
        assert_eq!(config.0.max_connections, 48);
    }
}
