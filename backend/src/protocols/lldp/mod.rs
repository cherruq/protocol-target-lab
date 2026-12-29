pub mod lldp_agent;

use crate::framework::registry::Protocol;
use std::sync::LazyLock;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/lldp/manifest.json"),
        None,
    )
});
