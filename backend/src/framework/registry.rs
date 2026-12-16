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
    pub protocol: &'static std::sync::LazyLock<Protocol>,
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
    pub image_id: Option<ImageId>,
    #[serde(default)]
    pub state_files: std::collections::BTreeMap<String, String>,
}

#[derive(serde::Deserialize)]
pub struct Protocol {
    pub protocol: String,
    #[serde(default)]
    pub images: Vec<Image>,
    #[serde(skip)]
    pub guidance: Option<&'static str>,
}

impl Protocol {
    pub fn parse(source: &str, guidance: Option<&'static str>) -> Self {
        let mut protocol: Self = serde_json::from_str(source).expect("invalid protocol manifest");
        protocol.guidance = guidance;
        protocol
    }
}

#[derive(serde::Deserialize, Debug, Ord, PartialOrd, Eq, PartialEq)]
#[serde(transparent)]
pub struct ImageId(pub String);

#[derive(serde::Deserialize)]
pub struct Image {
    pub image_id: ImageId,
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
    pub fn runtime(&self) -> Option<&'static Image> {
        assert_eq!(self.manifest.role_id, self.entry.role_id);
        assert_eq!(self.protocol.protocol, self.entry.protocol);
        match (&self.manifest.image, &self.manifest.image_id) {
            (Some(image), None) => Some(image),
            (None, Some(id)) => Some(
                self.protocol
                    .images
                    .iter()
                    .find(|i| &i.image_id == id)
                    .expect("unresolved shared image"),
            ),
            (None, None) => None,
            _ => panic!("ambiguous image binding"),
        }
    }

    pub fn image(&self) -> Option<(&'static str, &'static str)> {
        self.runtime()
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

pub struct RuntimeImage {
    pub definition: &'static Image,
    pub roles: Vec<&'static str>,
    pub shared: bool,
}

pub fn runtime_images() -> std::collections::BTreeMap<&'static str, RuntimeImage> {
    let mut images = std::collections::BTreeMap::new();
    for module in crate::protocols::MODULES {
        if let Some(definition) = module.runtime() {
            let runtime = images
                .entry(definition.image_id.0.as_str())
                .or_insert_with(|| RuntimeImage {
                    definition,
                    roles: vec![],
                    shared: module.manifest.image_id.is_some(),
                });
            assert!(
                std::ptr::eq(runtime.definition, definition),
                "duplicate image definition"
            );
            runtime.roles.push(module.entry.role_id);
        }
    }
    images
}
