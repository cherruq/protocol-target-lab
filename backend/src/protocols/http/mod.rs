use crate::framework::registry::Protocol;
use std::sync::LazyLock;
pub mod common;
pub mod http_client;
pub mod http_server;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/http/manifest.json"),
        None,
    )
    .with_routes(common::routes)
});
