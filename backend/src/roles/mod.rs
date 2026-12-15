pub mod bfd_peer;
pub mod config;
pub mod http_client;
pub mod http_server;
#[cfg(feature = "test-role")]
pub mod test_counter;
pub mod verification;
pub use crate::framework::registry::{Entry, Kind, ProtocolRoleModule};

pub const MODULES: &[ProtocolRoleModule] = &[
    http_server::MODULE,
    bfd_peer::MODULE,
    http_client::MODULE,
    #[cfg(feature = "test-role")]
    test_counter::MODULE,
];
pub fn published_module(id: &str) -> Option<&'static ProtocolRoleModule> {
    MODULES.iter().find(|module| module.entry.role_id == id)
}

pub async fn stop_all(deployment: &str) -> anyhow::Result<()> {
    http_client::workspace::clear_workers(deployment).await
}

pub struct State {
    pub http_client: std::sync::Arc<http_client::workspace::Workspace>,
    #[cfg(feature = "test-role")]
    pub counter: std::sync::atomic::AtomicU64,
}
impl State {
    pub fn new(settings: &crate::storage::Settings, deployment: &str) -> Self {
        Self {
            http_client: http_client::initialize(settings, deployment),
            #[cfg(feature = "test-role")]
            counter: Default::default(),
        }
    }
    pub async fn refresh(&self) {
        self.http_client.refresh_image().await;
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_modules_have_unique_ids_and_complete_bindings() {
        let product: serde_json::Value =
            serde_json::from_str(include_str!("../../../roles/product.json")).unwrap();
        let mut expected = product["role_ids"].as_array().unwrap().clone();
        if cfg!(feature = "test-role") {
            expected.extend_from_slice(product["test_role_ids"].as_array().unwrap());
        }
        assert_eq!(MODULES.len(), expected.len());
        let mut names = std::collections::HashSet::new();
        let mut keys = std::collections::HashSet::new();
        for (module, id) in MODULES.iter().zip(expected) {
            let manifest = module.manifest;
            assert!(manifest.state_files.values().all(|name| names.insert(name)));
            assert_eq!(module.entry.role_id, id);
            assert_eq!(manifest.role_id, id);
            assert_eq!(module.page, id);
            assert!(!module.entry.name.is_empty());
            assert!(!module.entry.protocol.is_empty());
            if let Some((key, image)) = module.image() {
                assert!(keys.insert(key));
                assert!(!image.is_empty());
            }
        }
    }

    #[test]
    fn unpublished_role_ids_are_not_resolvable() {
        for id in [
            "http",
            "unknown_role",
            "legacy-role",
            "Bad_ID",
            "http__server",
        ] {
            assert!(published_module(id).is_none(), "{id}");
        }
    }
}
