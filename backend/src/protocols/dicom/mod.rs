use crate::framework::registry::Protocol;
use std::sync::LazyLock;
pub mod dicom_scp;

pub static PROTOCOL: LazyLock<Protocol> = LazyLock::new(|| {
    Protocol::parse(
        include_str!("../../../../protocols/dicom/manifest.json"),
        None,
    )
});
