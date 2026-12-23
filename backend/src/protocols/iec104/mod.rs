use crate::framework::registry::Protocol;
use std::sync::LazyLock;
pub mod iec104_server;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/iec104/manifest.json"),
        None,
    )
});
