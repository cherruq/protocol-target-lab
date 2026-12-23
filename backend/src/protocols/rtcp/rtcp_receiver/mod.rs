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
        "../../../../../protocols/rtcp/rtcp_receiver/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/rtcp/rtcp_receiver/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "rtcp_receiver",
        protocol: "rtcp",
        role: Kind::Service,
        name: "RTCP Receiver",
    },
    page: "rtcp_receiver",
    service: Some(|| {
        crate::model::Instance::new("rtcp-demo".into(), config::RtcpConfig::default())
    }),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(details),
    schema: Some(config::schema),
    invoke: managed::invoke_managed_role,
    describe,
};

impl ManagedConfig for config::RtcpConfig {
    const ROLE_ID: &'static str = MODULE.entry.role_id;
    fn validate(&self) -> anyhow::Result<()> {
        config::RtcpConfig::validate(self)
    }
    fn patch(&self, value: Value) -> anyhow::Result<Self> {
        config::RtcpConfig::patch(self, value)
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
    details["implementation"] = json!("stdlib RFC3550 RTCPv2 SR+SDES compound receiver");
    details["supported_transports"] = json!(["UDP"]);
    details["packet_profiles"] = json!(["sr-sdes"]);
    details["rtcp_reply_expected"] = json!(false);
    details
}

pub(crate) fn describe(
    manager: Shared,
    entry: crate::protocols::Entry,
) -> futures_util::future::BoxFuture<'static, Result<Value, ApiError>> {
    Box::pin(managed::describe(
        manager,
        entry,
        json!({"max_packet_size": 1500}),
        json!({"method": "ALL", "path": config::PATH}),
    ))
}

pub fn verification(_: &config::RtcpConfig) -> Value {
    json!({
        "cases": config::CASES,
        "paths": [config::PATH],
        "path_label": "会话标识"
    })
}

pub fn connection(config: &config::RtcpConfig) -> Value {
    let host = if config.bind_ip == "0.0.0.0" {
        "<target-ip>"
    } else {
        config.bind_ip.as_str()
    };
    json!({
        "base_url": format!("rtcp://{host}:{}", config.port),
        "host": host,
        "port": config.port,
        "max_packet_size": config.max_packet_size,
        "packet_profile": config.packet_profile,
        "rtcp_reply_expected": false,
        "commands": [
            "plabctl invoke rtcp_receiver --input request.json"
        ],
        "notes": [
            "Independent SR+SDES CNAME compound receiver; no RR or ACK; RTP workspace is not required",
            "Observer listens only on 127.0.0.1:18082 and is never exposed externally; tests verify fresh real UDP received bytes",
            "Sender-declared counters differ from actual receiver traffic; exact NTP64 is represented as hexadecimal"
        ]
    })
}

#[cfg(test)]
mod persistence {
    use super::MODULE;
    use crate::protocols::rtcp::rtcp_receiver::config::PacketProfile;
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
                "port": 15005,
                "max_packet_size": 1500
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
        let crate::model::ProtocolConfig::Rtcp(applied) = saved.applied_config.as_ref().unwrap()
        else {
            panic!("unexpected applied role");
        };
        let crate::model::ProtocolConfig::Rtcp(config) = &saved.config else {
            panic!("unexpected saved role");
        };
        assert_eq!(applied.port, 5005);
        assert_eq!(applied.max_packet_size, 2048);
        assert_eq!(applied.packet_profile, PacketProfile::SrSdes);
        assert_eq!(config.port, 15005);
        assert_eq!(config.max_packet_size, 1500);
        assert_eq!(config.packet_profile, PacketProfile::SrSdes);
    }
}
