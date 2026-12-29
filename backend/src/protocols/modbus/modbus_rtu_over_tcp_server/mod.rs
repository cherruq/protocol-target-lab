use super::common::{
    config::{ModbusServerConfig, ModbusServerSpec},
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
        "../../../../../protocols/modbus/modbus_rtu_over_tcp_server/manifest.json"
    ))
});

pub const SPEC: ModbusServerSpec = ModbusServerSpec {
    role_id: "modbus_rtu_over_tcp_server",
    display_name: "Modbus RTU over TCP Server",
    instance_id: "modbus-rtu-over-tcp-demo",
    framer: "rtu",
    default_port: 502,
    path: "modbus-rtu-over-tcp",
    scheme: "modbus+rtu",
    transport_label: "Modbus RTU over TCP (CRC-16)",
    worker_entry: "rtu_over_tcp_server.py",
    helper_name: None,
    serial_symlink: None,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ModbusRtuOverTcpConfig(pub ModbusServerConfig);

impl Default for ModbusRtuOverTcpConfig {
    fn default() -> Self {
        Self(ModbusServerConfig::default_for(&SPEC))
    }
}

pub struct ModbusRtuOverTcpVerification;

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: Some(include_str!(
        "../../../../../protocols/modbus/modbus_rtu_over_tcp_server/descriptions/zh-CN.json"
    )),
    entry: Entry {
        role_id: "modbus_rtu_over_tcp_server",
        protocol: "modbus",
        role: Kind::Service,
        name: "Modbus RTU over TCP Server",
    },
    page: "modbus_rtu_over_tcp_server",
    service: Some(|| {
        crate::model::Instance::new(SPEC.instance_id.into(), ModbusRtuOverTcpConfig::default())
    }),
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

impl ManagedConfig for ModbusRtuOverTcpConfig {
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

impl ManagedVerification for ModbusRtuOverTcpVerification {
    type Config = ModbusRtuOverTcpConfig;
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
        _: &'a Self::Config,
        _: &'a TestRun,
        _: &'a str,
        _: &'a [Value],
        _: &'a mut Value,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }
}
