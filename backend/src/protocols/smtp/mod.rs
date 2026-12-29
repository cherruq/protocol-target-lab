use crate::framework::registry::Protocol;
use std::sync::LazyLock;
pub mod smtp_server;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/smtp/manifest.json"),
        None,
    )
});
