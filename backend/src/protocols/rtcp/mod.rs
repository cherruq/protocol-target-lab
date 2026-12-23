use crate::framework::registry::Protocol;
use std::sync::LazyLock;
pub mod rtcp_receiver;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/rtcp/manifest.json"),
        None,
    )
});
