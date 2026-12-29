use crate::framework::registry::Protocol;
use std::sync::LazyLock;

pub mod common;
pub mod rip_v1_router;
pub mod rip_v2_router;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/rip/manifest.json"),
        Some(include_str!(
            "../../../../protocols/rip/common/descriptions/zh-CN.json"
        )),
    )
});
