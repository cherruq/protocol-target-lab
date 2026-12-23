use crate::framework::registry::Protocol;
use std::sync::LazyLock;
pub mod rtp_receiver;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/rtp/manifest.json"),
        None,
    )
});
