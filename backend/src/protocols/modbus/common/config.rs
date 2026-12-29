use crate::{
    api::ApiError,
    framework::{Failure, registry::Entry},
    manager::{Data, Shared},
    shared::managed,
};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::Ipv4Addr;

pub const MIN_UNIT_ID: u8 = 1;
pub const MAX_UNIT_ID: u8 = 247;
pub const MIN_CONNECTIONS: u16 = 1;
// Unmodified pymodbus 3.17.0 enforces 1 <= max_connections <= 100 in ModbusBaseServer.
pub const MAX_CONNECTIONS: u16 = 100;
pub const MIN_SEED_LEN: usize = 1;
pub const MAX_SEED_LEN: usize = 16;

#[derive(Clone, Copy, Debug)]
pub struct ModbusServerSpec {
    pub role_id: &'static str,
    pub display_name: &'static str,
    pub instance_id: &'static str,
    pub framer: &'static str,
    pub default_port: u16,
    pub path: &'static str,
    pub scheme: &'static str,
    pub transport_label: &'static str,
    pub worker_entry: &'static str,
    pub helper_name: Option<&'static str>,
    pub serial_symlink: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ResponseMode {
    #[default]
    Normal,
    IllegalFunction,
    SlaveBusy,
}

impl ResponseMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::IllegalFunction => "illegal_function",
            Self::SlaveBusy => "slave_busy",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub role: &'static str,
    pub ip: Ipv4Addr,
    pub port: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModbusServerConfig {
    pub bind_ip: String,
    pub port: u16,
    pub unit_id: u8,
    pub allow_write: bool,
    pub holding_register_seed: Vec<u16>,
    pub max_connections: u16,
    pub response_mode: ResponseMode,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModbusServerPatch {
    bind_ip: Option<String>,
    port: Option<u16>,
    unit_id: Option<u8>,
    allow_write: Option<bool>,
    holding_register_seed: Option<Vec<u16>>,
    max_connections: Option<u16>,
    response_mode: Option<ResponseMode>,
}

impl ModbusServerConfig {
    pub fn default_for(spec: &ModbusServerSpec) -> Self {
        Self {
            bind_ip: "0.0.0.0".into(),
            port: spec.default_port,
            unit_id: 1,
            allow_write: false,
            holding_register_seed: vec![100, 200, 300, 400],
            max_connections: 32,
            response_mode: ResponseMode::Normal,
        }
    }

    pub fn needs_privileged_port(&self) -> bool {
        self.port < 1024
    }

    pub fn probe_ip(&self) -> &str {
        if self.bind_ip == "0.0.0.0" {
            "127.0.0.1"
        } else {
            &self.bind_ip
        }
    }

    pub fn endpoint(&self) -> Result<Endpoint> {
        let ip = parse_bind_ip(&self.bind_ip)?;
        Ok(Endpoint {
            role: "port",
            ip,
            port: self.port,
        })
    }

    pub fn validate(&self) -> Result<()> {
        let _ = parse_bind_ip(&self.bind_ip)?;
        if self.port == 0 {
            return Err(Failure::invalid_input(
                "config.port: must be between 1 and 65535",
            ));
        }
        if !(MIN_UNIT_ID..=MAX_UNIT_ID).contains(&self.unit_id) {
            return Err(Failure::invalid_input(format!(
                "config.unit_id: must be between {MIN_UNIT_ID} and {MAX_UNIT_ID}"
            )));
        }
        if !(MIN_SEED_LEN..=MAX_SEED_LEN).contains(&self.holding_register_seed.len()) {
            return Err(Failure::invalid_input(format!(
                "config.holding_register_seed: must contain {MIN_SEED_LEN} to {MAX_SEED_LEN} uint16 registers"
            )));
        }
        if !(MIN_CONNECTIONS..=MAX_CONNECTIONS).contains(&self.max_connections) {
            return Err(Failure::invalid_input(format!(
                "config.max_connections: must be between {MIN_CONNECTIONS} and {MAX_CONNECTIONS}"
            )));
        }
        Ok(())
    }

    pub fn patch(&self, value: Value) -> Result<Self> {
        if let Some(map) = value.as_object() {
            for (key, field) in map {
                if field.is_null() {
                    return Err(Failure::invalid_input(format!(
                        "config.{key}: null is not allowed"
                    )));
                }
            }
        }
        let patch: ModbusServerPatch = serde_json::from_value(value)
            .map_err(|error| Failure::invalid_input(format!("config: {error}")))?;
        let mut next = self.clone();
        if let Some(v) = patch.bind_ip {
            next.bind_ip = v;
        }
        if let Some(v) = patch.port {
            next.port = v;
        }
        if let Some(v) = patch.unit_id {
            next.unit_id = v;
        }
        if let Some(v) = patch.allow_write {
            next.allow_write = v;
        }
        if let Some(v) = patch.holding_register_seed {
            next.holding_register_seed = v;
        }
        if let Some(v) = patch.max_connections {
            next.max_connections = v;
        }
        if let Some(v) = patch.response_mode {
            next.response_mode = v;
        }
        next.validate()?;
        Ok(next)
    }

    pub fn cases(&self) -> Vec<&'static str> {
        let mut cases = vec!["READ_REGISTERS", "EXCEPTION_CHECK", "ALL"];
        if self.allow_write && self.response_mode == ResponseMode::Normal {
            cases.push("WRITE_ROUNDTRIP");
        }
        cases
    }
}

pub fn parse_bind_ip(value: &str) -> Result<Ipv4Addr> {
    if value.trim() != value || value.is_empty() {
        return Err(Failure::invalid_input(
            "config.bind_ip: must be an IPv4 address without surrounding whitespace",
        ));
    }
    let ip: Ipv4Addr = value
        .parse()
        .context("config.bind_ip: must be a valid IPv4 address")
        .map_err(|err| Failure::invalid_input(err.to_string()))?;
    if ip.is_multicast() || ip == Ipv4Addr::BROADCAST {
        bail!(Failure::invalid_input(
            "config.bind_ip: cannot be multicast or broadcast"
        ));
    }
    Ok(ip)
}

pub fn schema(spec: &ModbusServerSpec) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "bind_ip": {
                "type": "string",
                "default": "0.0.0.0",
                "description": "IPv4 address to bind (0.0.0.0 or a host unicast IPv4)"
            },
            "port": {
                "type": "integer",
                "minimum": 1,
                "maximum": 65535,
                "default": spec.default_port
            },
            "unit_id": {
                "type": "integer",
                "minimum": MIN_UNIT_ID,
                "maximum": MAX_UNIT_ID,
                "default": 1
            },
            "allow_write": {
                "type": "boolean",
                "default": false
            },
            "holding_register_seed": {
                "type": "array",
                "minItems": MIN_SEED_LEN,
                "maxItems": MAX_SEED_LEN,
                "items": {
                    "type": "integer",
                    "minimum": 0,
                    "maximum": 65535
                },
                "default": [100, 200, 300, 400]
            },
            "max_connections": {
                "type": "integer",
                "minimum": MIN_CONNECTIONS,
                "maximum": MAX_CONNECTIONS,
                "default": 32
            },
            "response_mode": {
                "type": "string",
                "enum": ["normal", "illegal_function", "slave_busy"],
                "default": "normal"
            }
        }
    })
}

pub fn details(
    spec: &ModbusServerSpec,
    data: &Data,
    entry: Entry,
    image_error: Option<&str>,
) -> Value {
    let mut info = managed::details(data, entry, image_error);
    info["framer"] = json!(spec.framer);
    info["transport"] = json!(spec.transport_label);
    info["response_modes"] = json!(["normal", "illegal_function", "slave_busy"]);
    if let Some(helper) = spec.helper_name {
        info["serial_helper"] = json!(format!("/usr/libexec/protocol-target-lab/{helper}"));
    }
    if let Some(symlink) = spec.serial_symlink {
        info["serial_symlink"] = json!(symlink);
    }
    info
}

pub fn describe(
    spec: &'static ModbusServerSpec,
    manager: Shared,
    entry: Entry,
) -> futures_util::future::BoxFuture<'static, Result<Value, ApiError>> {
    let sample_port = if spec.default_port < 1024 {
        15020
    } else {
        spec.default_port
    };
    Box::pin(managed::describe(
        manager,
        entry,
        json!({
            "port": sample_port,
            "unit_id": 1,
            "allow_write": false,
            "response_mode": "normal"
        }),
        json!({"method": "ALL", "path": spec.path}),
    ))
}

pub fn verification(spec: &ModbusServerSpec, config: &ModbusServerConfig) -> Value {
    json!({
        "cases": config.cases(),
        "paths": [spec.path],
        "path_label": "通道"
    })
}

pub fn connection(spec: &ModbusServerSpec, config: &ModbusServerConfig) -> Value {
    let host = if config.bind_ip == "0.0.0.0" {
        "<target-ip>"
    } else {
        config.bind_ip.as_str()
    };
    let base_url = format!("{}://{host}:{}", spec.scheme, config.port);
    let mut commands = Vec::new();
    if let Some(helper) = spec.helper_name {
        commands.push(format!(
            "sudo /usr/libexec/protocol-target-lab/{helper} start --host {host} --port {}",
            config.port
        ));
    }
    commands.push(format!(
        "plabctl invoke {} --input request.json",
        spec.role_id
    ));
    let mut notes = vec![
        format!(
            "Framer: {} ({}) · Unit ID: {} · Holding registers 0..{} seeded with {:?}",
            spec.framer,
            spec.transport_label,
            config.unit_id,
            config.holding_register_seed.len().saturating_sub(1),
            config.holding_register_seed
        ),
        format!(
            "allow_write={} · max_connections={} · response_mode={} (memory-only state resets on restart)",
            config.allow_write,
            config.max_connections,
            config.response_mode.as_str()
        ),
    ];
    if let Some(symlink) = spec.serial_symlink {
        notes.push(format!(
            "Optional host local PTY symlink: {symlink} (dialout 0660, managed by root-owned helper)"
        ));
    }
    json!({
        "base_url": base_url,
        "host": host,
        "port": config.port,
        "framer": spec.framer,
        "transport": spec.transport_label,
        "unit_id": config.unit_id,
        "allow_write": config.allow_write,
        "holding_register_seed": config.holding_register_seed,
        "max_connections": config.max_connections,
        "response_mode": config.response_mode,
        "serial_symlink": spec.serial_symlink,
        "commands": commands,
        "notes": notes
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_SPEC: ModbusServerSpec = ModbusServerSpec {
        role_id: "sample_role",
        display_name: "Sample Modbus",
        instance_id: "sample-modbus",
        framer: "socket",
        default_port: 502,
        path: "modbus-sample",
        scheme: "modbus",
        transport_label: "Modbus TCP",
        worker_entry: "tcp_server.py",
        helper_name: None,
        serial_symlink: None,
    };

    #[test]
    fn rejects_invalid_null_and_unknown_fields() {
        let base = ModbusServerConfig::default_for(&TEST_SPEC);
        assert!(base.validate().is_ok());
        assert_eq!(
            base.cases(),
            vec!["READ_REGISTERS", "EXCEPTION_CHECK", "ALL"]
        );

        for bad in [
            json!({"port": 0}),
            json!({"port": null}),
            json!({"unit_id": 0}),
            json!({"unit_id": 248}),
            json!({"holding_register_seed": []}),
            json!({"holding_register_seed": [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17]}),
            json!({"max_connections": 0}),
            json!({"max_connections": 101}),
            json!({"bind_ip": "224.0.0.1"}),
            json!({"bind_ip": "255.255.255.255"}),
            json!({"bind_ip": " 127.0.0.1 "}),
            json!({"response_mode": "unknown"}),
            json!({"unknown_field": 1}),
        ] {
            assert!(base.patch(bad.clone()).is_err(), "{bad}");
        }

        let writable = base.patch(json!({"allow_write": true})).unwrap();
        assert!(writable.cases().contains(&"WRITE_ROUNDTRIP"));
        let fault_writable = writable
            .patch(json!({"response_mode": "slave_busy"}))
            .unwrap();
        assert!(!fault_writable.cases().contains(&"WRITE_ROUNDTRIP"));
    }
}
