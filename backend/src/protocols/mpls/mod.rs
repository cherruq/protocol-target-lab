pub mod mpls_icmp_echo_responder;

use crate::framework::registry::Protocol;
use std::sync::LazyLock;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/mpls/manifest.json"),
        None,
    )
});
