pub mod igmp_member;

use crate::framework::registry::Protocol;
use std::sync::LazyLock;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/igmp/manifest.json"),
        None,
    )
});
