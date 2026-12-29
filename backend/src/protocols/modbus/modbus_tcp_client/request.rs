use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::IpAddr;

pub const MIN_UNIT_ID: u8 = 1;
pub const MAX_UNIT_ID: u8 = 247;
pub const MAX_READ_QUANTITY: u16 = 125;
pub const MIN_TIMEOUT_MS: u32 = 200;
pub const MAX_TIMEOUT_MS: u32 = 15_000;
pub const MIN_COUNT: u16 = 1;
pub const MAX_COUNT: u16 = 100;
pub const MIN_INTERVAL_MS: u32 = 0;
pub const MAX_INTERVAL_MS: u32 = 5_000;

pub const FUNCTION_CODES: &[&str] = &[
    "fc01_read_coils",
    "fc02_read_discrete_inputs",
    "fc03_read_holding_registers",
    "fc04_read_input_registers",
    "fc05_write_single_coil",
    "fc06_write_single_register",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputError {
    pub field: &'static str,
    pub message: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum WriteValue {
    Bool(bool),
    Register(u16),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Form {
    pub host: String,
    pub port: u16,
    pub unit_id: u8,
    pub function_code: String,
    pub address: u16,
    pub quantity: u16,
    pub write_value: WriteValue,
    pub timeout_ms: u32,
    pub count: u16,
    pub interval_ms: u32,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 502,
            unit_id: 1,
            function_code: "fc03_read_holding_registers".into(),
            address: 0,
            quantity: 4,
            write_value: WriteValue::Register(0),
            timeout_ms: 2000,
            count: 1,
            interval_ms: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AttemptError {
    pub kind: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Attempt {
    pub responded: bool,
    pub exception_code: Option<u8>,
    pub exception_name: Option<String>,
    pub elapsed_ms: u64,
    pub values: Vec<Value>,
    pub error: Option<AttemptError>,
}

fn valid_host(host: &str) -> bool {
    if host.is_empty() || host.trim() != host || host.len() > 253 {
        return false;
    }
    if host
        .bytes()
        .any(|b| b.is_ascii_whitespace() || b < 0x20 || b == 0x7f)
        || host.contains(['/', '@', '\\'])
    {
        return false;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return !ip.is_unspecified()
            && !ip.is_multicast()
            && !matches!(ip, IpAddr::V4(v4) if v4 == std::net::Ipv4Addr::BROADCAST);
    }
    let trimmed = host.strip_suffix('.').unwrap_or(host);
    !trimmed.is_empty()
        && trimmed.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

impl Form {
    pub fn validate(&self) -> Result<(), InputError> {
        if !valid_host(&self.host) {
            return Err(InputError {
                field: "host",
                message: "目标主机必须是有效的单播 IP 地址或主机名。",
            });
        }
        if self.port == 0 {
            return Err(InputError {
                field: "port",
                message: "目标端口必须在 1 到 65535 之间。",
            });
        }
        if !(MIN_UNIT_ID..=MAX_UNIT_ID).contains(&self.unit_id) {
            return Err(InputError {
                field: "unit_id",
                message: "站号 unit_id 必须在 1 到 247 之间。",
            });
        }
        if !FUNCTION_CODES.contains(&self.function_code.as_str()) {
            return Err(InputError {
                field: "function_code",
                message: "不支持的 Modbus 功能码。",
            });
        }
        if !(1..=MAX_READ_QUANTITY).contains(&self.quantity) {
            return Err(InputError {
                field: "quantity",
                message: "读取数量必须在 1 到 125 之间。",
            });
        }
        let is_read = matches!(
            self.function_code.as_str(),
            "fc01_read_coils"
                | "fc02_read_discrete_inputs"
                | "fc03_read_holding_registers"
                | "fc04_read_input_registers"
        );
        if is_read && u32::from(self.address) + u32::from(self.quantity) > 65_536 {
            return Err(InputError {
                field: "address",
                message: "起始地址与读取数量之和不能超过 65536。",
            });
        }
        match self.function_code.as_str() {
            "fc05_write_single_coil" => {
                if !matches!(self.write_value, WriteValue::Bool(_)) {
                    return Err(InputError {
                        field: "write_value",
                        message: "FC05 写单个线圈要求 write_value 为布尔值（true/false）。",
                    });
                }
            }
            "fc06_write_single_register" => {
                if !matches!(self.write_value, WriteValue::Register(_)) {
                    return Err(InputError {
                        field: "write_value",
                        message: "FC06 写单个寄存器要求 write_value 为 0 到 65535 的整数。",
                    });
                }
            }
            _ => {}
        }
        if !(MIN_TIMEOUT_MS..=MAX_TIMEOUT_MS).contains(&self.timeout_ms) {
            return Err(InputError {
                field: "timeout_ms",
                message: "超时时间必须在 200 到 15000 毫秒之间。",
            });
        }
        if !(MIN_COUNT..=MAX_COUNT).contains(&self.count) {
            return Err(InputError {
                field: "count",
                message: "发送次数必须在 1 到 100 之间。",
            });
        }
        if !(MIN_INTERVAL_MS..=MAX_INTERVAL_MS).contains(&self.interval_ms) {
            return Err(InputError {
                field: "interval_ms",
                message: "发送间隔必须在 0 到 5000 毫秒之间。",
            });
        }
        Ok(())
    }
}

pub fn limits() -> Value {
    json!({
        "function_codes": FUNCTION_CODES,
        "min_unit_id": MIN_UNIT_ID,
        "max_unit_id": MAX_UNIT_ID,
        "max_read_quantity": MAX_READ_QUANTITY,
        "min_timeout_ms": MIN_TIMEOUT_MS,
        "max_timeout_ms": MAX_TIMEOUT_MS,
        "min_count": MIN_COUNT,
        "max_count": MAX_COUNT,
        "min_interval_ms": MIN_INTERVAL_MS,
        "max_interval_ms": MAX_INTERVAL_MS
    })
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "limits": limits(),
        "required": [
            "host",
            "port",
            "unit_id",
            "function_code",
            "address",
            "quantity",
            "write_value",
            "timeout_ms",
            "count",
            "interval_ms"
        ],
        "properties": {
            "host": {"type": "string", "minLength": 1, "maxLength": 253, "default": "127.0.0.1"},
            "port": {"type": "integer", "minimum": 1, "maximum": 65535, "default": 502},
            "unit_id": {"type": "integer", "minimum": MIN_UNIT_ID, "maximum": MAX_UNIT_ID, "default": 1},
            "function_code": {"type": "string", "enum": FUNCTION_CODES, "default": "fc03_read_holding_registers"},
            "address": {"type": "integer", "minimum": 0, "maximum": 65535, "default": 0},
            "quantity": {"type": "integer", "minimum": 1, "maximum": MAX_READ_QUANTITY, "default": 4},
            "write_value": {
                "oneOf": [
                    {"type": "boolean"},
                    {"type": "integer", "minimum": 0, "maximum": 65535}
                ],
                "default": 0
            },
            "timeout_ms": {"type": "integer", "minimum": MIN_TIMEOUT_MS, "maximum": MAX_TIMEOUT_MS, "default": 2000},
            "count": {"type": "integer", "minimum": MIN_COUNT, "maximum": MAX_COUNT, "default": 1},
            "interval_ms": {"type": "integer", "minimum": MIN_INTERVAL_MS, "maximum": MAX_INTERVAL_MS, "default": 0}
        }
    })
}
