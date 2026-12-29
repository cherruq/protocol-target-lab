use crate::framework::registry::Protocol;
use std::sync::LazyLock;
pub mod soap_server;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/soap/manifest.json"),
        None,
    )
});
