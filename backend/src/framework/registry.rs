use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Service,
    Client,
    Peer,
}

#[derive(Clone, Copy)]
pub struct Entry {
    pub role_id: &'static str,
    pub protocol: &'static str,
    pub role: Kind,
    pub name: &'static str,
}

#[derive(Clone, Copy)]
pub struct ProtocolRoleModule {
    pub entry: Entry,
    pub manifest: &'static std::sync::LazyLock<Manifest>,
    pub guidance: Option<&'static str>,
    pub page: &'static str,
    pub service: Option<fn() -> crate::model::Instance>,
    pub details: Option<fn(&crate::manager::Manager, &crate::manager::Data) -> serde_json::Value>,
    pub schema: Option<fn() -> serde_json::Value>,
    pub describe: DescribeRole,
    pub invoke: fn(
        crate::manager::Shared,
        Entry,
        String,
        serde_json::Value,
    ) -> futures_util::future::BoxFuture<'static, serde_json::Value>,
}

type Description = Result<serde_json::Value, crate::api::ApiError>;
type DescribeRole =
    fn(crate::manager::Shared, Entry) -> futures_util::future::BoxFuture<'static, Description>;

#[derive(serde::Deserialize)]
pub struct Manifest {
    pub role_id: String,
    pub image: Option<Image>,
    #[serde(default)]
    pub state_files: std::collections::BTreeMap<String, String>,
}

#[derive(serde::Deserialize)]
pub struct Image {
    pub key: String,
    pub reference: String,
    pub labels: std::collections::BTreeMap<String, String>,
}

impl Manifest {
    pub fn parse(source: &str) -> Self {
        let manifest: Self = serde_json::from_str(source).expect("invalid embedded role manifest");
        for name in manifest.state_files.values() {
            assert!(
                name.strip_suffix(".json").is_some_and(|stem| {
                    stem.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                        && stem.bytes().all(|b| {
                            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-')
                        })
                }) && name != "instances.json",
                "invalid role state file"
            );
        }
        manifest
    }
}

impl ProtocolRoleModule {
    pub fn image(&self) -> Option<(&'static str, &'static str)> {
        assert_eq!(self.manifest.role_id, self.entry.role_id);
        self.manifest
            .image
            .as_ref()
            .map(|i| (i.key.as_str(), i.reference.as_str()))
    }

    pub fn config_schema(&self) -> Option<serde_json::Value> {
        let mut value = (self.schema?)();
        value["role_id"] = self.entry.role_id.into();
        value["role"] = serde_json::json!(self.entry.role);
        value["protocol"] = self.entry.protocol.into();
        Some(value)
    }
}
