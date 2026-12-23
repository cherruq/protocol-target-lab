use crate::framework::registry::Protocol;
use std::sync::LazyLock;
pub mod mqtt_broker;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/mqtt/manifest.json"),
        None,
    )
});
