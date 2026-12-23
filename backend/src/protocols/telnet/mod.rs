use crate::framework::registry::Protocol;
use std::sync::LazyLock;
pub mod telnet_server;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/telnet/manifest.json"),
        None,
    )
});
