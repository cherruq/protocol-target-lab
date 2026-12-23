use crate::framework::registry::Protocol;
use std::sync::LazyLock;
pub mod mqtt_sn_gateway;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/mqtt_sn/manifest.json"),
        None,
    )
});
