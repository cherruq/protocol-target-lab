use crate::framework::registry::Protocol;
use std::sync::LazyLock;

pub mod common;
pub mod modbus_ascii_server;
pub mod modbus_rtu_over_tcp_server;
pub mod modbus_rtu_server;
pub mod modbus_tcp_client;
pub mod modbus_tcp_server;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/modbus/manifest.json"),
        Some(include_str!(
            "../../../../protocols/modbus/common/descriptions/zh-CN.json"
        )),
    )
});
