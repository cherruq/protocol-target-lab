use crate::framework::registry::{Entry, Kind, Manifest, ProtocolRoleModule};
use std::sync::LazyLock;

static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::parse(include_str!(
        "../../../../../protocols/test_pair/test_pair_client/manifest.json"
    ))
});

pub const INSTANCE: &str = "pair-client";
pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    entry: Entry {
        role_id: "test_pair_client",
        protocol: "test_pair",
        role: Kind::Client,
        name: "Pair Client",
    },
    protocol: &super::PROTOCOL,
    manifest: &MANIFEST,
    guidance: Some(include_str!(
        "../../../../../protocols/test_pair/test_pair_client/descriptions/zh-CN.json"
    )),
    page: "test_pair_client",
    service: None,
    init: None,
    stop_all: Some(|deployment| {
        Box::pin(
            async move { super::common::stop(&deployment, INSTANCE, MODULE.entry.role_id).await },
        )
    }),
    logs: Some(|manager, entry| {
        Box::pin(super::common::log_snapshot(
            manager,
            entry.role_id,
            INSTANCE,
        ))
    }),
    details: None,
    schema: Some(super::common::schema),
    describe: super::common::describe,
    invoke: |manager, entry, op, input| {
        Box::pin(super::common::invoke(
            manager,
            entry,
            INSTANCE,
            "client.py",
            op,
            input,
        ))
    },
};
