use crate::framework::registry::Protocol;
use std::sync::LazyLock;
pub mod iec101_slave;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/iec101/manifest.json"),
        None,
    )
});
