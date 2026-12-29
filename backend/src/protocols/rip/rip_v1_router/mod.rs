use super::common::{
    config::{RipCommonConfig, RipSpec, V1_CASES, connection_basic, schema, verification_spec},
    link, runtime,
    verification::{self, RipVerificationState},
};
use crate::{
    api::ApiError,
    framework::registry::{Entry, Kind, Manifest, ProtocolRoleModule},
    manager::Shared,
    model::ProtocolConfig,
    shared::managed::{self, ManagedConfig, ManagedVerification, StartPlan},
    storage::Settings,
    testing::TestRun,
};
use anyhow::{Result, bail};
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::LazyLock;

static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::parse(include_str!(
        "../../../../../protocols/rip/rip_v1_router/manifest.json"
    ))
});

fn extract_v1(cfg: &ProtocolConfig) -> Option<RipCommonConfig> {
    match cfg {
        ProtocolConfig::RipV1(c) => Some(c.to_common()),
        _ => None,
    }
}

fn into_v1(cfg: RipCommonConfig) -> ProtocolConfig {
    ProtocolConfig::from(RipV1Config::from_common(cfg))
}

pub const SPEC: RipSpec = RipSpec {
    role_id: "rip_v1_router",
    display_name: "RIPv1 Router",
    instance_id: "rip-v1-router-demo",
    rip_version: 1,
    supports_auth: false,
    rfc_label: "RFC 1058 RIPv1",
    mode_label: "mode broadcast",
    tag: "rip1",
    mgmt_bridge_prefix: "prp1m",
    data_bridge_prefix: "prp1d",
    observer_port: 18092,
    path: "rip-v1",
    worker_entry: "run_rip_v1.py",
    verify_entry: "verify_rip_v1.py",
    default_subnet_cidr: "10.240.51.0/24",
    default_router_ip: "10.240.51.2",
    default_peer_ip: "10.240.51.3",
    default_router_id: "10.240.51.2",
    default_advertised_routes: &["192.168.101.0/24", "192.168.102.0/24"],
    cases: V1_CASES,
    extract_config: extract_v1,
    into_protocol: into_v1,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RipV1Config {
    pub subnet_cidr: String,
    pub router_ip: String,
    pub peer_ip: String,
    pub router_id: String,
    pub update_time: u16,
    pub timeout_time: u16,
    pub advertised_routes: Vec<String>,
}

impl RipV1Config {
    pub fn to_common(&self) -> RipCommonConfig {
        RipCommonConfig {
            subnet_cidr: self.subnet_cidr.clone(),
            router_ip: self.router_ip.clone(),
            peer_ip: self.peer_ip.clone(),
            router_id: self.router_id.clone(),
            update_time: self.update_time,
            timeout_time: self.timeout_time,
            advertised_routes: self.advertised_routes.clone(),
            auth_mode: String::new(),
            auth_password: String::new(),
        }
    }

    pub fn from_common(c: RipCommonConfig) -> Self {
        Self {
            subnet_cidr: c.subnet_cidr,
            router_ip: c.router_ip,
            peer_ip: c.peer_ip,
            router_id: c.router_id,
            update_time: c.update_time,
            timeout_time: c.timeout_time,
            advertised_routes: c.advertised_routes,
        }
    }
}

impl Default for RipV1Config {
    fn default() -> Self {
        Self::from_common(RipCommonConfig::default_for(&SPEC))
    }
}

pub struct RipV1Verification(RipVerificationState);

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/rip/rip_v1_router/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "rip_v1_router",
        protocol: "rip",
        role: Kind::Peer,
        name: "RIPv1 Router",
    },
    page: "rip_v1_router",
    service: Some(|| crate::model::Instance::new(SPEC.instance_id.into(), RipV1Config::default())),
    init: None,
    stop_all: None,
    logs: Some(managed::logs),
    details: Some(|_, data, image_error| runtime::details(&SPEC, data, MODULE.entry, image_error)),
    schema: Some(|| schema(&SPEC)),
    invoke,
    describe,
};

fn describe(manager: Shared, entry: Entry) -> BoxFuture<'static, Result<Value, ApiError>> {
    runtime::describe(&SPEC, manager, entry)
}

fn invoke(
    manager: Shared,
    entry: Entry,
    operation: String,
    input: Value,
) -> BoxFuture<'static, Value> {
    runtime::invoke(&SPEC, manager, entry, operation, input)
}

impl ManagedConfig for RipV1Config {
    const ROLE_ID: &'static str = MODULE.entry.role_id;

    fn validate(&self) -> Result<()> {
        self.to_common().validate(&SPEC)
    }

    fn patch(&self, value: Value) -> Result<Self> {
        Ok(Self::from_common(self.to_common().patch(&SPEC, value)?))
    }

    fn connection(&self) -> Value {
        connection_basic(&SPEC, &self.to_common(), None)
    }

    fn connection_with_context(
        &self,
        settings: &Settings,
        _deployment: &str,
        _instance: &str,
    ) -> Result<Value> {
        Ok(connection_basic(
            &SPEC,
            &self.to_common(),
            Some(settings.image_for(MODULE.entry.role_id)),
        ))
    }

    fn verification(&self) -> Value {
        verification_spec(&SPEC)
    }

    fn matches_resource(&self, value: &Value) -> bool {
        link::container_matches(value, &self.to_common())
    }

    fn service_args(&self, image: String, args: &mut Vec<String>) -> Result<()> {
        runtime::service_args(&SPEC, &self.to_common(), image, args)
    }

    fn probe<'a>(
        &'a self,
        _deployment: &'a str,
        _instance: &'a str,
        _source_id: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { bail!("RIPv1 readiness requires manager settings") })
    }

    fn probe_with_settings<'a>(
        &'a self,
        settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
        source_id: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let common = self.to_common();
            runtime::probe(&SPEC, &common, settings, deployment, instance, source_id).await
        })
    }

    fn check_candidate<'a>(
        &'a self,
        _own: Option<&'a Self>,
        _own_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { bail!("RIPv1 preflight requires manager settings") })
    }

    fn preflight_start<'a>(
        &'a self,
        settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
        own: Option<&'a Self>,
        own_id: Option<&'a str>,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let common = self.to_common();
            let old_common = own.map(Self::to_common);
            runtime::preflight(
                &SPEC,
                &common,
                settings,
                deployment,
                instance,
                old_common.as_ref(),
                own_id,
            )
            .await
        })
    }

    fn prepare_start<'a>(
        &'a self,
        settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
        _previous: Option<&'a Self>,
    ) -> BoxFuture<'a, Result<StartPlan>> {
        Box::pin(async move {
            let common = self.to_common();
            runtime::prepare_start(&SPEC, &common, settings, deployment, instance).await
        })
    }

    fn on_start_failure<'a>(
        &'a self,
        settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(runtime::on_start_failure(
            &SPEC, settings, deployment, instance,
        ))
    }

    fn cleanup_after_stop<'a>(
        &'a self,
        settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(runtime::cleanup_after_stop(
            &SPEC, settings, deployment, instance,
        ))
    }

    fn reconcile_running<'a>(
        &'a self,
        settings: &'a Settings,
        deployment: &'a str,
        instance: &'a str,
        source_id: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let common = self.to_common();
            runtime::reconcile_running(&SPEC, &common, settings, deployment, instance, source_id)
                .await
        })
    }
}

impl ManagedVerification for RipV1Verification {
    type Config = RipV1Config;
    const LIMITS: (u64, u64) = verification::LIMITS;
    const STDERR_LIMIT: usize = verification::STDERR_LIMIT;
    const STRICT_STDERR: bool = true;
    const CLEANUP_TIMEOUT_SECS: u64 = verification::CLEANUP_TIMEOUT_SECS;

    fn validate(config: &Self::Config, request: &Value) -> Result<()> {
        verification::validate(&SPEC, &config.to_common(), request)
    }

    fn preflight<'a>(
        _config: &'a Self::Config,
        _request: &'a Value,
        _metadata: &'a Value,
        _resource: &'a Value,
        _image: &'a str,
        _deployment: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { bail!("RIPv1 verification preflight requires manager settings") })
    }

    fn preflight_with_settings<'a>(
        config: &'a Self::Config,
        settings: &'a Settings,
        request: &'a Value,
        metadata: &'a Value,
        resource: &'a Value,
        image_id: &'a str,
        deployment: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let common = config.to_common();
            verification::preflight_with_settings(
                &SPEC, &common, settings, request, metadata, resource, image_id, deployment,
            )
            .await
        })
    }

    fn prepare<'a>(
        _config: &'a Self::Config,
        _run: &'a TestRun,
        _deployment: &'a str,
        _image: &'a str,
        _args: &'a mut Vec<String>,
    ) -> BoxFuture<'a, Result<Self>> {
        Box::pin(async { bail!("RIPv1 verification prepare requires manager settings") })
    }

    fn prepare_with_settings<'a>(
        config: &'a Self::Config,
        settings: &'a Settings,
        run: &'a TestRun,
        deployment: &'a str,
        image: &'a str,
        args: &'a mut Vec<String>,
    ) -> BoxFuture<'a, Result<Self>> {
        Box::pin(async move {
            let common = config.to_common();
            let state = verification::prepare_with_settings(
                &SPEC, &common, settings, run, deployment, image, args,
            )
            .await?;
            Ok(Self(state))
        })
    }

    fn confirm<'a>(
        self,
        _config: &'a Self::Config,
        _run: &'a TestRun,
        _deployment: &'a str,
        _target: &'a [Value],
        report: &'a mut Value,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            report["passed"] = false.into();
            report["error"] = "RIPv1 confirmation requires manager settings".into();
        })
    }

    fn confirm_with_settings<'a>(
        self,
        config: &'a Self::Config,
        settings: &'a Settings,
        run: &'a TestRun,
        deployment: &'a str,
        target: &'a [Value],
        report: &'a mut Value,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let common = config.to_common();
            verification::confirm_with_settings(
                self.0, &SPEC, &common, settings, run, deployment, target, report,
            )
            .await;
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn default_v1_validates_and_rejects_vlsm_or_auth_fields() {
        let cfg = RipV1Config::default();
        assert!(cfg.validate().is_ok());
        assert!(
            cfg.patch(json!({"advertised_routes": ["10.99.1.0/26"]}))
                .is_err()
        );
        assert!(
            cfg.patch(json!({"subnet_cidr": "10.240.51.0/024"}))
                .is_err()
        );
        assert!(
            cfg.patch(json!({"subnet_cidr": "10.240.51.0/+24"}))
                .is_err()
        );
        assert!(
            cfg.patch(json!({"advertised_routes": ["192.168.101.0/024"]}))
                .is_err()
        );
        assert!(cfg.patch(json!({"auth_mode": "none"})).is_err());
        assert!(
            cfg.patch(json!({"timeout_time": 12, "update_time": 5}))
                .is_err()
        );
        assert!(
            cfg.patch(json!({"advertised_routes": ["172.30.0.0/16", "192.168.105.0/24"]}))
                .is_ok()
        );
        assert!(
            RipV1Verification::validate(&cfg, &json!({"method": "ALL", "path": "rip-v1"})).is_ok()
        );
        assert!(
            RipV1Verification::validate(&cfg, &json!({"method": "AUTH_REJECT", "path": "rip-v1"}))
                .is_err()
        );
    }

    #[test]
    fn v1_report_contract_checks_exact_count() {
        let common = RipV1Config::default().to_common();
        let mut r = json!({
            "protocol": "rip",
            "rip_version": 1,
            "passed": true,
            "checks": [
                {"name": "REQUEST_TABLE", "passed": true},
                {"name": "ROUTE_LEARN_WITHDRAW", "passed": true},
                {"name": "VERSION_AND_MALFORMED", "passed": true}
            ],
            "summary": {"total": 3, "passed": 3, "failed": 0, "tx_packets": 5, "rx_packets": 2}
        });
        assert!(verification::validate_report(&SPEC, &common, &r, "ALL").is_ok());
        assert!(verification::validate_report(&SPEC, &common, &r, "REQUEST_TABLE").is_err());
        r["checks"] = json!([]);
        r["summary"]["total"] = json!(0);
        r["summary"]["passed"] = json!(0);
        assert!(verification::validate_report(&SPEC, &common, &r, "ALL").is_err());
    }
}
