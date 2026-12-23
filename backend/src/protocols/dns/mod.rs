use crate::framework::registry::Protocol;
use std::sync::LazyLock;
pub mod dns_server;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/dns/manifest.json"),
        None,
    )
});
