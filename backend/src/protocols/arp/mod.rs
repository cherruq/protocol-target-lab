use crate::framework::registry::Protocol;
use std::sync::LazyLock;

pub mod arp_client;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/arp/manifest.json"),
        None,
    )
});
