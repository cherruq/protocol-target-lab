use crate::framework::registry::Protocol;
use std::sync::LazyLock;

pub mod common;
pub mod ntp_client;
pub mod ntp_server;
pub mod sntp_client;
pub mod sntp_server;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/ntp/manifest.json"),
        Some(include_str!(
            "../../../../protocols/ntp/common/descriptions/zh-CN.json"
        )),
    )
});
