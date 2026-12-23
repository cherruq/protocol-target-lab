use crate::framework::registry::Protocol;
use std::sync::LazyLock;
pub mod test_counter;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/counter/manifest.json"),
        None,
    )
});
