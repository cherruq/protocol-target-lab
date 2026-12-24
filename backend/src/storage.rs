use crate::model::Document;
use anyhow::{Context, Result};
use fs2::FileExt;
use std::{
    fs::{File, OpenOptions},
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

#[derive(Clone)]
pub struct Settings {
    pub config: PathBuf,
    pub data: PathBuf,
    pub listen: String,
    pub images: std::collections::HashMap<&'static str, String>,
}
fn parse_defaults(text: &str) -> Result<std::collections::HashMap<String, String>> {
    let mut defaults = std::collections::HashMap::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
    {
        let (key, value) = line
            .split_once('=')
            .context("invalid manager defaults; expected KEY=VALUE")?;
        if !["PLAB_CONFIG_FILE", "PLAB_DATA_DIR", "PLAB_LISTEN"].contains(&key)
            && !crate::protocols::MODULES
                .iter()
                .any(|m| m.image().is_some_and(|(k, _)| k == key))
        {
            anyhow::bail!("unsupported key in manager defaults: {key}");
        }
        let value = value.trim();
        let value = if value.len() >= 2
            && ((value.starts_with('\'') && value.ends_with('\''))
                || (value.starts_with('"') && value.ends_with('"')))
        {
            &value[1..value.len() - 1]
        } else {
            value
        };
        defaults.insert(key.to_owned(), value.to_owned());
    }
    Ok(defaults)
}
impl Settings {
    pub fn env() -> Result<Self> {
        let env_path = std::env::var("PLAB_ENV_FILE")
            .unwrap_or_else(|_| "/etc/default/protocol-target-lab-roles".into());
        let defaults = match std::fs::read_to_string(&env_path) {
            Ok(text) => parse_defaults(&text)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => std::collections::HashMap::new(),
            Err(e) => return Err(e).context("cannot read manager defaults"),
        };
        let value = |key: &str, fallback: &str| {
            std::env::var(key)
                .ok()
                .or_else(|| defaults.get(key).cloned())
                .unwrap_or_else(|| fallback.into())
        };
        Ok(Self {
            config: value(
                "PLAB_CONFIG_FILE",
                "/etc/protocol-target-lab-roles/instances.json",
            )
            .into(),
            data: value("PLAB_DATA_DIR", "/var/lib/protocol-target-lab-roles").into(),
            listen: value("PLAB_LISTEN", "0.0.0.0:18000"),
            images: crate::protocols::MODULES
                .iter()
                .filter_map(|m| {
                    m.image()
                        .map(|(key, default)| (m.entry.role_id, value(key, default)))
                })
                .collect(),
        })
    }
    pub fn image_for(&self, role: &str) -> &str {
        &self.images[role]
    }
    pub fn lock(&self, name: &str) -> Result<File> {
        std::fs::create_dir_all(&self.data)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.data.join(name))?;
        file.try_lock_exclusive()
            .with_context(|| format!("another operation holds {name}"))?;
        Ok(file)
    }
}

// A directory sync error happens after the replacement is already visible.
pub(crate) fn write_private_json(
    path: &Path,
    value: &impl serde::Serialize,
    sync_directory: impl FnOnce(&File) -> std::io::Result<()>,
) -> std::io::Result<bool> {
    use std::{
        fs::{File, OpenOptions},
        io::Write,
        os::unix::fs::OpenOptionsExt,
    };
    let parent = path
        .parent()
        .expect("private JSON belongs to manager data directory");
    let directory = File::open(parent)?;
    let temporary = parent.join(format!(".private-state-{}.tmp", uuid::Uuid::new_v4()));
    let mut output = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temporary)?;
    let written = (|| {
        serde_json::to_writer(&mut output, value)?;
        output.write_all(b"\n")?;
        output.sync_all()?;
        std::fs::rename(&temporary, path)
    })();
    if let Err(error) = written {
        let _ = std::fs::remove_file(temporary);
        return Err(error);
    }
    Ok(sync_directory(&directory).is_ok())
}

pub fn save(path: &Path, doc: &Document) -> Result<()> {
    let parent = path.parent().context("configuration path has no parent")?;
    std::fs::create_dir_all(parent)?;
    let temporary = parent.join(format!(".instances-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| -> Result<()> {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)?;
        f.write_all(&serde_json::to_vec_pretty(doc)?)?;
        f.write_all(b"\n")?;
        f.sync_all()?;
        std::fs::rename(&temporary, path)?;
        File::open(parent)?.sync_all()?;
        Ok(())
    })();
    if temporary.exists() {
        let _ = std::fs::remove_file(temporary);
    }
    result.with_context(|| format!("cannot save {}", path.display()))
}
pub fn load(settings: &Settings) -> Result<Document> {
    if !settings.config.try_exists()? {
        // A missing existing config must not silently create a new deployment.
        if settings.data.join("deployment-id").try_exists()? {
            anyhow::bail!(
                "configuration missing: {} (deployment marker exists)",
                settings.config.display()
            );
        }
        for module in crate::protocols::MODULES {
            for file in module.manifest.state_files.values() {
                match settings.data.join(file).symlink_metadata() {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                    Ok(_) => anyhow::bail!(
                        "cannot initialize over existing {} state",
                        module.entry.role_id
                    ),
                }
            }
        }
        let d = Document::new();
        save(&settings.config, &d)?;
        std::fs::write(settings.data.join("deployment-id"), &d.deployment_id)?;
        return Ok(d);
    }
    let bytes = std::fs::read(&settings.config)?;
    let mut d: Document = serde_json::from_slice(&bytes)
        .with_context(|| format!("invalid configuration {}", settings.config.display()))?;
    d.validate()?;
    let marker = settings.data.join("deployment-id");
    let owner = std::fs::read_to_string(&marker)
        .context("existing configuration requires its deployment ownership marker")?;
    if owner.trim() != d.deployment_id {
        anyhow::bail!("deployment_id does not match persistent ownership marker");
    }
    let mut changed = false;
    for mut default in Document::new().instances {
        if d.instances.iter().any(|i| i.role_id == default.role_id) {
            continue;
        }
        let base = default.id.clone();
        let mut suffix = 2;
        while d.instances.iter().any(|i| i.id == default.id) {
            default.id = format!("{base}-{suffix}");
            suffix += 1;
        }
        d.instances.push(default);
        changed = true;
    }
    if changed {
        d.validate()?;
        save(&settings.config, &d)?;
    }
    for i in &mut d.instances {
        i.status = if i.error.is_some() {
            "error"
        } else if i.enabled {
            "checking"
        } else {
            "stopped"
        }
        .into();
    }
    Ok(d)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn previous_release_state_is_rejected_without_claiming_ownership() {
        let fixture = Fixture::new();
        let settings = fixture.settings();
        let mut previous = Document::new();
        previous.schema_version = 4;
        save(&settings.config, &previous).unwrap();
        let original = std::fs::read(&settings.config).unwrap();
        assert!(load(&settings).is_err());
        assert_eq!(std::fs::read(&settings.config).unwrap(), original);
        assert!(!settings.data.join("deployment-id").exists());
    }

    #[test]
    fn old_role_or_field_is_rejected_even_with_current_version_and_marker() {
        let fixture = Fixture::new();
        let settings = fixture.settings();
        let doc = load(&settings).unwrap();
        for legacy_field in [false, true] {
            let mut json = serde_json::to_value(&doc).unwrap();
            let instance = json["instances"][0].as_object_mut().unwrap();
            if legacy_field {
                let id = instance.remove("role_id").unwrap();
                instance.insert(["protocol", "id"].join("_"), id);
            } else {
                instance.insert("role_id".into(), ["http", "server"].join("-").into());
            }
            let bytes = serde_json::to_vec(&json).unwrap();
            std::fs::write(&settings.config, &bytes).unwrap();
            assert!(load(&settings).is_err());
            assert_eq!(std::fs::read(&settings.config).unwrap(), bytes);
            assert_eq!(
                std::fs::read_to_string(settings.data.join("deployment-id")).unwrap(),
                doc.deployment_id
            );
        }
    }

    pub(crate) struct Fixture(PathBuf);
    impl Fixture {
        pub(crate) fn new() -> Self {
            let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("build/tests")
                .join(uuid::Uuid::new_v4().to_string());
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        pub(crate) fn settings(&self) -> Settings {
            Settings {
                config: self.0.join("instances.json"),
                data: self.0.clone(),
                listen: "127.0.0.1:0".into(),
                images: Default::default(),
            }
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn new_deployment_does_not_adopt_residual_role_files() {
        for file in crate::protocols::MODULES
            .iter()
            .flat_map(|module| module.manifest.state_files.values())
        {
            let fixture = Fixture::new();
            let settings = fixture.settings();
            let form = settings.data.join(file);
            std::fs::write(&form, b"existing").unwrap();
            assert!(load(&settings).is_err());
            assert_eq!(std::fs::read(form).unwrap(), b"existing");
            assert!(!settings.config.exists());
            assert!(!settings.data.join("deployment-id").exists());
        }
    }
    #[test]
    fn existing_configuration_cannot_recreate_a_missing_ownership_marker() {
        let fixture = Fixture::new();
        let settings = fixture.settings();
        load(&settings).unwrap();
        let marker = settings.data.join("deployment-id");
        let before = std::fs::read(&settings.config).unwrap();
        std::fs::remove_file(&marker).unwrap();
        assert!(load(&settings).is_err());
        assert!(!marker.exists());
        assert_eq!(std::fs::read(&settings.config).unwrap(), before);
    }
    #[test]
    fn corrupted_config_is_preserved_and_missing_existing_config_is_rejected() {
        let f = Fixture::new();
        let s = f.settings();
        let d = load(&s).unwrap();
        assert!(!d.instances[0].enabled);
        assert!(d.instances[0].applied_config.is_none());
        std::fs::write(&s.config, b"broken configuration").unwrap();
        assert!(load(&s).is_err());
        assert_eq!(std::fs::read(&s.config).unwrap(), b"broken configuration");
        std::fs::remove_file(&s.config).unwrap();
        assert!(load(&s).is_err());
        assert!(!s.config.exists());
    }
    #[test]
    fn duplicate_protocol_is_rejected_without_changing_file_or_marker() {
        let f = Fixture::new();
        let s = f.settings();
        let mut d = load(&s).unwrap();
        let mut second = d.instances[0].clone();
        second.id = "http-second".into();
        d.instances.push(second);
        save(&s.config, &d).unwrap();
        let bytes = std::fs::read(&s.config).unwrap();
        let marker = std::fs::read(s.data.join("deployment-id")).unwrap();
        assert!(
            format!("{:#}", load(&s).err().unwrap()).contains("multiple workspaces for role http")
        );
        assert_eq!(std::fs::read(&s.config).unwrap(), bytes);
        assert_eq!(std::fs::read(s.data.join("deployment-id")).unwrap(), marker);
    }
    #[test]
    fn empty_document_restores_only_disabled_workspace_after_marker_check() {
        let f = Fixture::new();
        let s = f.settings();
        let mut d = load(&s).unwrap();
        d.instances.clear();
        save(&s.config, &d).unwrap();
        let managed_count = crate::protocols::MODULES
            .iter()
            .filter(|module| module.service.is_some())
            .count();
        assert!(managed_count >= 2);
        let loaded = load(&s).unwrap();
        assert_eq!(loaded.deployment_id, d.deployment_id);
        assert_eq!(loaded.instances.len(), managed_count);
        let i = &loaded.instances[0];
        assert_eq!(i.id, "http-demo");
        assert!(!i.enabled);
        assert!(i.applied_config.is_none());
        assert_eq!(load(&s).unwrap().instances.len(), managed_count);
        d.deployment_id = uuid::Uuid::new_v4().to_string();
        save(&s.config, &d).unwrap();
        let bytes = std::fs::read(&s.config).unwrap();
        assert!(load(&s).is_err());
        assert_eq!(std::fs::read(&s.config).unwrap(), bytes);
    }
    #[test]
    fn missing_bfd_workspace_does_not_replace_a_running_http_snapshot() {
        let f = Fixture::new();
        let settings = f.settings();
        let mut doc = load(&settings).unwrap();
        doc.instances.truncate(1);
        let http = &mut doc.instances[0];
        http.id = "bfd-demo".into();
        http.enabled = true;
        http.applied_config = Some(http.config.clone());
        let applied = http.config.fingerprint();
        save(&settings.config, &doc).unwrap();
        let loaded = load(&settings).unwrap();
        assert_eq!(loaded.deployment_id, doc.deployment_id);
        assert_eq!(loaded.instances[0].id, "bfd-demo");
        assert!(loaded.instances[0].enabled);
        assert_eq!(
            loaded.instances[0]
                .applied_config
                .as_ref()
                .unwrap()
                .fingerprint(),
            applied
        );
        assert_eq!(loaded.instances[1].id, "bfd-demo-2");
        assert!(!loaded.instances[1].enabled && loaded.instances[1].applied_config.is_none());
    }

    #[test]
    fn mismatched_protocol_variant_is_rejected_without_migration() {
        let f = Fixture::new();
        let settings = f.settings();
        let mut doc = load(&settings).unwrap();
        doc.instances[0].role_id = "dns".into();
        save(&settings.config, &doc).unwrap();
        let bytes = std::fs::read(&settings.config).unwrap();
        assert!(load(&settings).is_err());
        assert_eq!(std::fs::read(&settings.config).unwrap(), bytes);
    }
    #[test]
    fn deployment_mismatch_cannot_claim_resources() {
        let f = Fixture::new();
        let s = f.settings();
        let mut d = load(&s).unwrap();
        d.deployment_id = uuid::Uuid::new_v4().to_string();
        save(&s.config, &d).unwrap();
        assert!(load(&s).is_err());
    }
    #[test]
    fn shared_defaults_and_role_overrides_are_accepted() {
        let shared = parse_defaults(include_str!("../../packaging/debian/default")).unwrap();
        assert!(!shared.keys().any(|k| k.ends_with("_IMAGE")));
        for (key, image) in crate::protocols::MODULES.iter().filter_map(|m| m.image()) {
            assert_eq!(
                parse_defaults(&format!("{key}={image}")).unwrap()[key],
                image
            );
            assert_eq!(
                parse_defaults(&format!("{key}='local/test:1'")).unwrap()[key],
                "local/test:1"
            );
            assert!(parse_defaults(key).is_err());
        }
        assert!(parse_defaults("PLAB_UNSUPPORTED_IMAGE=value").is_err());
    }
}
