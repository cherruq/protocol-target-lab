use crate::framework::registry::{Entry, Kind, Manifest, ProtocolRoleModule};
use std::sync::LazyLock;

static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::parse(include_str!(
        "../../../../../protocols/test_pair/test_pair_server/manifest.json"
    ))
});

pub const INSTANCE: &str = "pair-server";
pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    entry: Entry {
        role_id: "test_pair_server",
        protocol: "test_pair",
        role: Kind::Service,
        name: "Pair Server",
    },
    protocol: &super::PROTOCOL,
    manifest: &MANIFEST,
    guidance: Some(include_str!(
        "../../../../../protocols/test_pair/test_pair_server/descriptions/zh-CN.json"
    )),
    page: "test_pair_server",
    service: None,
    details: None,
    schema: Some(super::common::schema),
    describe: super::common::describe,
    invoke: |manager, entry, op, input| {
        Box::pin(super::common::invoke(
            manager,
            entry,
            INSTANCE,
            "server.py",
            op,
            input,
        ))
    },
};
