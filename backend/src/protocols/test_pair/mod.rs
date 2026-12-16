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

pub async fn stop_all(deployment: &str) -> anyhow::Result<()> {
    common::stop(
        deployment,
        test_pair_client::INSTANCE,
        test_pair_client::MODULE.entry.role_id,
    )
    .await?;
    common::stop(
        deployment,
        test_pair_server::INSTANCE,
        test_pair_server::MODULE.entry.role_id,
    )
    .await
}
