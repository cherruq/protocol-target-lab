use crate::framework::registry::Protocol;
use std::sync::LazyLock;
pub mod dlt645_meter;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/dlt645/manifest.json"),
        None,
    )
});
