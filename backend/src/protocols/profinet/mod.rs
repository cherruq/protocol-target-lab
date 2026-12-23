pub mod profinet_target;

use crate::framework::registry::Protocol;
use std::sync::LazyLock;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/profinet/manifest.json"),
        None,
    )
});
