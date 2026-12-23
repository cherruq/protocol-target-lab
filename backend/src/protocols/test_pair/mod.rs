use crate::framework::registry::Protocol;
use std::sync::LazyLock;
pub mod common;
pub mod test_pair_client;
pub mod test_pair_server;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/test_pair/manifest.json"),
        Some(include_str!(
            "../../../../protocols/test_pair/common/descriptions/zh-CN.json"
        )),
    )
});
