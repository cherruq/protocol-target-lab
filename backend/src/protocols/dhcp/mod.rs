pub mod dhcp_server;

use crate::framework::registry::Protocol;
use std::sync::LazyLock;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/dhcp/manifest.json"),
        None,
    )
});
