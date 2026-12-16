pub mod bfd;
pub mod config;
#[cfg(feature = "test-role")]
pub mod counter;
pub mod http;
#[cfg(feature = "test-pair")]
pub mod test_pair;
pub mod verification;
pub use crate::framework::registry::{Entry, ProtocolRoleModule};

pub const MODULES: &[ProtocolRoleModule] = &[
    http::http_server::MODULE,
    bfd::bfd_peer::MODULE,
    http::http_client::MODULE,
    #[cfg(feature = "test-role")]
    counter::test_counter::MODULE,
    #[cfg(feature = "test-pair")]
    test_pair::test_pair_client::MODULE,
    #[cfg(feature = "test-pair")]
    test_pair::test_pair_server::MODULE,
];
pub use crate::framework::registry::runtime_images;
pub fn published_module(id: &str) -> Option<&'static ProtocolRoleModule> {
    MODULES.iter().find(|module| module.entry.role_id == id)
}

pub async fn stop_all(deployment: &str) -> anyhow::Result<()> {
    #[cfg(feature = "test-pair")]
    test_pair::stop_all(deployment).await?;
    http::http_client::workspace::clear_workers(deployment).await
}

pub struct State {
    pub http_client: std::sync::Arc<http::http_client::workspace::Workspace>,
    #[cfg(feature = "test-role")]
    pub counter: std::sync::atomic::AtomicU64,
}
impl State {
    pub fn new(settings: &crate::storage::Settings, deployment: &str) -> Self {
        Self {
            http_client: http::http_client::initialize(settings, deployment),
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
            serde_json::from_str(include_str!("../../../product.json")).unwrap();
        let expected = product["roles"]
            .as_array()
            .unwrap()
            .iter()
            .chain(
                product["test_roles"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|item| {
                        (cfg!(feature = "test-role") && item["protocol"] == "counter")
                            || (cfg!(feature = "test-pair") && item["protocol"] == "test_pair")
                    }),
            )
            .collect::<Vec<_>>();
        assert_eq!(MODULES.len(), expected.len());
        let mut names = std::collections::HashSet::new();
        let mut keys = std::collections::HashMap::new();
        for (module, id) in MODULES.iter().zip(expected) {
            assert_eq!(module.entry.protocol, id["protocol"]);
            let id = id["role_id"].as_str().unwrap();
            let manifest = module.manifest;
            assert!(manifest.state_files.values().all(|name| names.insert(name)));
            assert_eq!(module.entry.role_id, id);
            assert_eq!(manifest.role_id, id);
            assert_eq!(module.page, id);
            assert!(!module.entry.name.is_empty());
            assert!(!module.entry.protocol.is_empty());
            if let Some((key, image)) = module.image() {
                if let Some(previous) = keys.insert(key, image) {
                    assert_eq!(previous, image);
                }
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
