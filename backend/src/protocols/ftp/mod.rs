use crate::framework::registry::Protocol;
use std::sync::LazyLock;
pub mod ftp_server;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/ftp/manifest.json"),
        None,
    )
});
