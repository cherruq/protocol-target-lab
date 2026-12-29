use crate::framework::registry::Protocol;
use std::sync::LazyLock;

pub mod common;
pub mod imap_server;
pub mod pop_server;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/mail/manifest.json"),
        Some(include_str!(
            "../../../../protocols/mail/common/descriptions/zh-CN.json"
        )),
    )
});
