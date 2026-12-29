use super::common::{
    config::{RipCommonConfig, RipSpec, V2_CASES, connection_basic, schema, verification_spec},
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
        "../../../../../protocols/rip/rip_v2_router/manifest.json"
    ))
});

fn extract_v2(cfg: &ProtocolConfig) -> Option<RipCommonConfig> {
    match cfg {
        ProtocolConfig::RipV2(c) => Some(c.to_common()),
        _ => None,
    }
}

fn into_v2(cfg: RipCommonConfig) -> ProtocolConfig {
    ProtocolConfig::from(RipV2Config::from_common(cfg))
}

pub const SPEC: RipSpec = RipSpec {
    role_id: "rip_v2_router",
    display_name: "RIPv2 Router",
    instance_id: "rip-v2-router-demo",
    rip_version: 2,
    supports_auth: true,
    rfc_label: "RFC 2453 RIPv2",
    mode_label: "mode multicast (224.0.0.9)",
    tag: "rip2",
    mgmt_bridge_prefix: "prp2m",
    data_bridge_prefix: "prp2d",
    observer_port: 18093,
    path: "rip-v2",
    worker_entry: "run_rip_v2.py",
    verify_entry: "verify_rip_v2.py",
    default_subnet_cidr: "10.240.52.0/24",
    default_router_ip: "10.240.52.2",
    default_peer_ip: "10.240.52.3",
    default_router_id: "10.240.52.2",
    default_advertised_routes: &["192.168.201.0/24", "10.99.1.0/26"],
    cases: V2_CASES,
    extract_config: extract_v2,
    into_protocol: into_v2,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RipV2Config {
    pub subnet_cidr: String,
    pub router_ip: String,
    pub peer_ip: String,
    pub router_id: String,
    pub update_time: u16,
    pub timeout_time: u16,
    pub advertised_routes: Vec<String>,
    pub auth_mode: String,
    pub auth_password: String,
}

impl RipV2Config {
    pub fn to_common(&self) -> RipCommonConfig {
        RipCommonConfig {
            subnet_cidr: self.subnet_cidr.clone(),
            router_ip: self.router_ip.clone(),
            peer_ip: self.peer_ip.clone(),
            router_id: self.router_id.clone(),
            update_time: self.update_time,
            timeout_time: self.timeout_time,
            advertised_routes: self.advertised_routes.clone(),
            auth_mode: self.auth_mode.clone(),
            auth_password: self.auth_password.clone(),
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
            auth_mode: c.auth_mode,
            auth_password: c.auth_password,
        }
    }
}

impl Default for RipV2Config {
    fn default() -> Self {
        Self::from_common(RipCommonConfig::default_for(&SPEC))
    }
}

pub struct RipV2Verification(RipVerificationState);

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/rip/rip_v2_router/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "rip_v2_router",
        protocol: "rip",
        role: Kind::Peer,
        name: "RIPv2 Router",
    },
    page: "rip_v2_router",
    service: Some(|| crate::model::Instance::new(SPEC.instance_id.into(), RipV2Config::default())),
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

impl ManagedConfig for RipV2Config {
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
        Box::pin(async { bail!("RIPv2 readiness requires manager settings") })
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
        Box::pin(async { bail!("RIPv2 preflight requires manager settings") })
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

impl ManagedVerification for RipV2Verification {
    type Config = RipV2Config;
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
        Box::pin(async { bail!("RIPv2 verification preflight requires manager settings") })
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
        Box::pin(async { bail!("RIPv2 verification prepare requires manager settings") })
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
            report["error"] = "RIPv2 confirmation requires manager settings".into();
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
    fn default_v2_validates_vlsm_and_redacts_password_in_connection() {
        let cfg = RipV2Config::default();
        assert!(cfg.validate().is_ok());
        assert!(
            RipV2Verification::validate(&cfg, &json!({"method": "AUTH_REJECT", "path": "rip-v2"}))
                .is_err()
        );

        let authed = cfg
            .patch(json!({"auth_mode": "plaintext", "auth_password": "SecretPass1"}))
            .unwrap();
        assert!(
            RipV2Verification::validate(
                &authed,
                &json!({"method": "AUTH_REJECT", "path": "rip-v2"})
            )
            .is_ok()
        );
        let conn = authed.connection();
        assert_eq!(conn["auth_mode"], "plaintext");
        assert_eq!(conn["auth_configured"], true);
        assert!(!conn.to_string().contains("SecretPass1"));

        assert!(cfg.patch(json!({"auth_password": "bad;pwd"})).is_err());
        assert!(cfg.patch(json!({"auth_password": "bad\"pwd"})).is_err());
        assert!(cfg.patch(json!({"auth_mode": "md5"})).is_err());
    }

    #[test]
    fn v2_report_contract_gates_auth_check_and_rejects_secret_leak() {
        let authed = RipV2Config::default()
            .patch(json!({"auth_mode": "plaintext", "auth_password": "SecretPass1"}))
            .unwrap()
            .to_common();
        let valid_report = json!({
            "protocol": "rip",
            "rip_version": 2,
            "scope": "isolated dual-bridge owned-data-l2 RFC 2453 RIPv2 verification against real BIRD 2.20.1",
            "passed": true,
            "checks": [
                {"name": "REQUEST_TABLE", "passed": true, "request": {"expected_prefixes": ["10.99.1.0/26"]}},
                {"name": "ROUTE_LEARN_WITHDRAW", "passed": true},
                {"name": "VERSION_AND_MALFORMED", "passed": true},
                {"name": "AUTH_REJECT", "passed": true, "request": {"auth_mode": "plaintext", "invalid_auth_sent": true}}
            ],
            "summary": {"total": 4, "passed": 4, "failed": 0, "tx_packets": 8, "rx_packets": 3}
        });
        assert!(verification::validate_report(&SPEC, &authed, &valid_report, "ALL").is_ok());

        // Valid passwords matching fixed structural tokens must NOT trigger false positives.
        for token_pwd in ["rip", "plaintext", "10", "true"] {
            let cfg_tok = RipV2Config::default()
                .patch(json!({"auth_mode": "plaintext", "auth_password": token_pwd}))
                .unwrap()
                .to_common();
            assert!(
                verification::validate_report(&SPEC, &cfg_tok, &valid_report, "ALL").is_ok(),
                "false positive leak detection for password '{token_pwd}'"
            );
        }

        // Actual secret leaks via password key, error field, or unexpected field MUST be rejected.
        let mut leak_field = valid_report.clone();
        leak_field["checks"][3]["leaked"] = json!("SecretPass1");
        assert!(verification::validate_report(&SPEC, &authed, &leak_field, "ALL").is_err());

        let mut leak_error = valid_report.clone();
        leak_error["error"] = json!("unexpected failure involving SecretPass1");
        assert!(verification::validate_report(&SPEC, &authed, &leak_error, "ALL").is_err());

        let mut leak_key = valid_report.clone();
        leak_key["checks"][3]["request"]["auth_password"] = json!("[REDACTED]");
        assert!(verification::validate_report(&SPEC, &authed, &leak_key, "ALL").is_err());

        // Non-canonical CIDR prefixes must be rejected.
        let cfg = RipV2Config::default();
        assert!(
            cfg.patch(json!({"subnet_cidr": "10.240.52.0/024"}))
                .is_err()
        );
        assert!(
            cfg.patch(json!({"subnet_cidr": "10.240.52.0/+24"}))
                .is_err()
        );
        assert!(
            cfg.patch(json!({"advertised_routes": ["10.99.1.0/026"]}))
                .is_err()
        );
    }
}
