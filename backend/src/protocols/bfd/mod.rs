use crate::framework::registry::Protocol;
use std::sync::LazyLock;
pub mod bfd_peer;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/bfd/manifest.json"),
        None,
    )
});
