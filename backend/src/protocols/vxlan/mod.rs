use crate::framework::registry::Protocol;
use std::sync::LazyLock;

pub mod vxlan_arp_responder;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/vxlan/manifest.json"),
        None,
    )
});
