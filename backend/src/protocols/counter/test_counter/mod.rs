//! Built only for the cross-entry integration suite.
use crate::framework::registry::{Entry, Kind, ProtocolRoleModule};
use serde_json::json;
use std::sync::atomic::Ordering;

use crate::framework::registry::Manifest;
use std::sync::LazyLock;

static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::parse(include_str!(
        "../../../../../protocols/counter/test_counter/manifest.json"
    ))
});

pub const MODULE: ProtocolRoleModule = ProtocolRoleModule {
    manifest: &MANIFEST,
    protocol: &super::PROTOCOL,
    guidance: None,
    entry: Entry {
        role_id: "test_counter",
        protocol: "counter",
        role: Kind::Client,
        name: "Test Counter",
    },
    page: "test_counter",
    service: None,
    schema: None,
    details: None,
    describe: |_, entry| {
        Box::pin(async move {
            Ok(
                json!({"role_id":entry.role_id,"name":entry.name,"sections":[],"notes":["Add a positive integer or read total."],"requests":{"add":{"operation":"add","input":3},"total":{"operation":"total","input":null}}}),
            )
        })
    },
    invoke: |manager, _, op, input| {
        Box::pin(async move {
            let result = match (op.as_str(), input.as_u64()) {
                ("add", Some(n)) if n > 0 => manager
                    .roles
                    .counter
                    .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |x| x.checked_add(n))
                    .ok()
                    .map(|x| x + n),
                ("total", _) if input.is_null() => {
                    Some(manager.roles.counter.load(Ordering::SeqCst))
                }
                _ => None,
            };
            match result {
                Some(n) => json!({"kind":"result","data":n}),
                None => json!({"kind":"rejected","data":{"message":"Expected positive integer"}}),
            }
        })
    },
};
