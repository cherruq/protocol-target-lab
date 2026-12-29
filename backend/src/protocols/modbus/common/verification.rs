use super::{
    config::{ModbusServerConfig, ModbusServerSpec},
    runtime,
};
use crate::{framework::Failure, shared::verification_client::MethodPathRequest, testing::TestRun};
use anyhow::Result;
use serde_json::Value;

pub const LIMITS: (u64, u64) = (512 * 1024, 45);

pub fn validate(
    spec: &ModbusServerSpec,
    config: &ModbusServerConfig,
    request: &Value,
) -> Result<()> {
    let parsed = MethodPathRequest::parse(request)?;
    if !config.cases().contains(&parsed.method.as_str()) || parsed.path != spec.path {
        return Err(Failure::invalid_input(format!(
            "config.test: choose an available Modbus verification case on path '{}' (WRITE_ROUNDTRIP requires allow_write=true and response_mode='normal')",
            spec.path
        )));
    }
    Ok(())
}

pub fn preflight(metadata: &Value, resource: &Value) -> Result<()> {
    if !runtime::has_required_labels(metadata) || !runtime::has_required_labels(resource) {
        return Err(Failure::conflict(
            "config.test: Modbus source and client require matching modbus/pymodbus schema image labels; save configuration and restart explicitly",
        ));
    }
    Ok(())
}

pub fn prepare(
    spec: &ModbusServerSpec,
    config: &ModbusServerConfig,
    run: &TestRun,
    image: &str,
    args: &mut Vec<String>,
) -> Result<()> {
    let parsed = MethodPathRequest::parse(&run.request)?;
    args.extend([
        "--entrypoint".into(),
        "python3".into(),
        image.into(),
        "-u".into(),
        "/opt/protocol-target-lab/modbus_verify.py".into(),
        "--framer".into(),
        spec.framer.into(),
        "--method".into(),
        parsed.method,
        "--path".into(),
        parsed.path,
        "--host".into(),
        config.probe_ip().into(),
        "--port".into(),
        config.port.to_string(),
        "--config-json".into(),
        serde_json::to_string(&run.applied_config)?,
    ]);
    Ok(())
}
