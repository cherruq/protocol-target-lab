use crate::{
    docker,
    framework::{Failure, registry::RoleStates},
    model::{DOCUMENT_VERSION, Document, ProtocolConfig},
    storage::{self, Settings},
};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::Mutex;

pub struct Data {
    pub doc: Document,
    pub config_error: Option<String>,
    pub docker_error: Option<String>,
    pub docker_version: Option<String>,
    pub events: VecDeque<String>,
    pub tests: HashMap<String, crate::testing::TestRun>,
}

#[derive(Default)]
struct ImageCache {
    initialized: bool,
    errors: HashMap<&'static str, String>,
}

pub struct Manager {
    roles: RoleStates,
    pub settings: Settings,
    pub data: Mutex<Data>,
    image_cache: Mutex<ImageCache>,
    image_refresh: Mutex<()>,
    pub session_id: String,
}
pub type Shared = Arc<Manager>;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl Manager {
    pub fn role_state<T: Send + Sync + 'static>(&self) -> &T {
        self.roles.get::<T>()
    }

    async fn refresh_images_locked(&self) -> HashMap<&'static str, String> {
        let mut errors = HashMap::new();
        for runtime in crate::protocols::runtime_images().values() {
            let first = runtime.roles[0];
            let image = self.settings.image_for(first);
            if let Err(error) = docker::prepare_runtime(image, &runtime.roles).await {
                let message = error.to_string();
                for &role in &runtime.roles {
                    errors.insert(role, message.clone());
                }
            }
        }
        let mut cache = self.image_cache.lock().await;
        cache.initialized = true;
        cache.errors = errors.clone();
        errors
    }

    pub async fn refresh_images(&self) -> HashMap<&'static str, String> {
        let _guard = self.image_refresh.lock().await;
        self.refresh_images_locked().await
    }

    pub async fn cached_image_errors(&self) -> HashMap<&'static str, String> {
        {
            let cache = self.image_cache.lock().await;
            if cache.initialized {
                return cache.errors.clone();
            }
        }
        let _guard = self.image_refresh.lock().await;
        {
            let cache = self.image_cache.lock().await;
            if cache.initialized {
                return cache.errors.clone();
            }
        }
        self.refresh_images_locked().await
    }

    pub(crate) async fn control(&self, id: &str) -> Result<std::fs::File> {
        let lock_name = format!("control-{id}.lock");
        for _ in 0..20 {
            if let Ok(lock) = self.settings.lock(&lock_name) {
                return Ok(lock);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        self.settings.lock(&lock_name).map_err(|_| Failure::busy())
    }

    pub fn new(settings: Settings) -> Self {
        let (doc, error) = match storage::load(&settings) {
            Ok(document) => (document, None),
            Err(error) => (
                Document {
                    schema_version: DOCUMENT_VERSION,
                    deployment_id: String::new(),
                    instances: vec![],
                },
                Some(format!("{error:#}")),
            ),
        };
        Self {
            roles: RoleStates::init(&settings, &doc.deployment_id),
            settings,
            data: Mutex::new(Data {
                doc,
                config_error: error,
                docker_error: Some("Connecting to Docker".into()),
                docker_version: None,
                events: VecDeque::new(),
                tests: crate::testing::empty_results(),
            }),
            image_cache: Mutex::new(ImageCache::default()),
            image_refresh: Mutex::new(()),
            session_id: uuid::Uuid::new_v4().to_string(),
        }
    }

    pub fn writable(data: &Data) -> Result<()> {
        if let Some(error) = &data.config_error {
            return Err(Failure::conflict(format!(
                "configuration is read-only: {error}"
            )));
        }
        Ok(())
    }

    pub fn persist(&self, data: &mut Data, mut next: Document) -> Result<()> {
        Self::writable(data)?;
        next.schema_version = crate::model::DOCUMENT_VERSION;
        next.validate()?;
        storage::save(&self.settings.config, &next)?;
        data.doc = next;
        Ok(())
    }

    pub fn event(data: &mut Data, message: String) {
        println!(
            "{}",
            json!({"source":"manager","time":now(),"message":message})
        );
        data.events
            .push_back(format!("[manager] {} {message}", now()));
        while data.events.len() > 100 {
            data.events.pop_front();
        }
    }

    pub async fn patch_config(&self, id: &str, patch: Value) -> Result<Value> {
        let _control = self.control(id).await?;
        let mut data = self.data.lock().await;
        let mut next = data.doc.clone();
        let instance = next
            .instances
            .iter_mut()
            .find(|instance| instance.id == id)
            .ok_or_else(|| Failure::not_found("instance not found"))?;
        instance.config = instance.config.patch(patch)?;
        let view = instance.view();
        self.persist(&mut data, next)?;
        Ok(view)
    }

    pub async fn begin(self: &Shared, id: &str, kind: &str) -> Result<String> {
        let control = self.control(id).await?;
        let operation = uuid::Uuid::new_v4().to_string();
        {
            let mut data = self.data.lock().await;
            let mut next = data.doc.clone();
            let instance = next
                .instances
                .iter_mut()
                .find(|instance| instance.id == id)
                .ok_or_else(|| Failure::not_found("instance not found"))?;
            if instance.current_operation.is_some() {
                return Err(Failure::conflict("instance operation already in progress"));
            }
            if kind != "stop" {
                instance.config.validate()?;
            }
            instance.enabled = kind != "stop";
            instance.current_operation = Some(json!({"id":operation,"kind":kind}));
            instance.status = if kind == "stop" {
                "stopping"
            } else {
                "starting"
            }
            .into();
            instance.retry_count = 0;
            self.persist(&mut data, next)?;
        }
        let manager = self.clone();
        let id = id.to_owned();
        let kind = kind.to_owned();
        tokio::spawn(async move {
            let _control = control;
            let result = manager.execute(&id, &kind, None).await;
            manager.finish(&id, &kind, result).await;
        });
        Ok(operation)
    }

    async fn execute(
        &self,
        id: &str,
        kind: &str,
        restore: Option<ProtocolConfig>,
    ) -> Result<Option<ProtocolConfig>> {
        let (deployment, instance) = {
            let data = self.data.lock().await;
            Self::writable(&data)?;
            (
                data.doc.deployment_id.clone(),
                data.doc
                    .instances
                    .iter()
                    .find(|instance| instance.id == id)
                    .context("instance not found")?
                    .clone(),
            )
        };
        let resources =
            docker::active_service_resources(&deployment, id, &instance.role_id).await?;
        if kind == "stop" {
            for resource in resources {
                docker::remove(&resource, &deployment, id).await?;
            }
            if let Some(applied) = instance.applied_config.as_ref() {
                applied
                    .cleanup_after_stop(&self.settings, &deployment, id)
                    .await?;
            }
            if instance.applied_config.as_ref() != Some(&instance.config) {
                instance
                    .config
                    .cleanup_after_stop(&self.settings, &deployment, id)
                    .await?;
            }
            return Ok(None);
        }
        let config = restore.unwrap_or(instance.config.clone());
        config.validate()?;
        let prepared_image =
            docker::prepare_image(self.settings.image_for(config.role_id()), config.role_id())
                .await
                .context(
                    "Protocol image is missing or incompatible; build/import matching assets first",
                )?;
        if let Some(existing) = resources.first() {
            if kind != "restart" && docker::running(existing) && docker::matches(existing, &config)
            {
                docker::probe_owned(
                    &self.settings,
                    &deployment,
                    id,
                    &docker::container_id(existing)?,
                    &config,
                )
                .await?;
                self.record_container(id, docker::container_id(existing)?)
                    .await;
                return Ok(Some(config));
            }
            if docker::running(existing)
                && instance
                    .applied_config
                    .as_ref()
                    .is_none_or(|applied| !docker::matches(existing, applied))
            {
                bail!(
                    "owned container configuration drift; refusing to stop an unrecognized resource"
                );
            }
        }
        let own_endpoint = resources
            .first()
            .filter(|resource| docker::running(resource))
            .and(instance.applied_config.as_ref());
        config
            .preflight_start(
                &self.settings,
                &deployment,
                id,
                own_endpoint,
                resources
                    .first()
                    .and_then(|resource| resource["Id"].as_str()),
            )
            .await?;
        for resource in &resources {
            docker::remove(resource, &deployment, id).await?;
        }
        let plan = config
            .prepare_start(
                &self.settings,
                &deployment,
                id,
                instance.applied_config.as_ref(),
            )
            .await?;
        let container =
            match docker::start_with_plan(&deployment, id, &config, &prepared_image, &plan).await {
                Ok(container) => container,
                Err(error) => {
                    if let Err(cleanup_error) = config
                        .on_start_failure(&self.settings, &deployment, id)
                        .await
                    {
                        bail!("{error:#}; startup rollback cleanup failed: {cleanup_error:#}");
                    }
                    return Err(error);
                }
            };
        let mut ready_error = "Protocol worker did not become ready".to_owned();
        for _ in 0..40 {
            match docker::probe_owned(&self.settings, &deployment, id, &container, &config).await {
                Ok(()) => {
                    let owned = docker::owned(&deployment, Some(id)).await?;
                    if owned.len() == 1
                        && docker::running(&owned[0])
                        && docker::container_id(&owned[0])? == container
                    {
                        if let Err(error) = config
                            .after_start_ready(&self.settings, &deployment, id)
                            .await
                        {
                            ready_error = format!("post-start hook failed: {error:#}");
                            break;
                        }
                        self.record_container(id, container.clone()).await;
                        return Ok(Some(config));
                    }
                    break;
                }
                Err(error) => ready_error = error.to_string(),
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        for resource in docker::owned(&deployment, Some(id)).await? {
            if docker::container_id(&resource)? == container {
                docker::remove(&resource, &deployment, id).await?;
            }
        }
        if let Err(cleanup_error) = config
            .on_start_failure(&self.settings, &deployment, id)
            .await
        {
            bail!(
                "Protocol readiness failed: {ready_error}; startup rollback cleanup failed: {cleanup_error:#}"
            );
        }
        bail!("Protocol readiness failed: {ready_error}")
    }

    async fn record_container(&self, id: &str, container: String) {
        let mut data = self.data.lock().await;
        if let Some(instance) = data
            .doc
            .instances
            .iter_mut()
            .find(|instance| instance.id == id)
        {
            instance.container_id = Some(container);
        }
    }

    async fn finish(&self, id: &str, kind: &str, result: Result<Option<ProtocolConfig>>) {
        let mut data = self.data.lock().await;
        let mut next = data.doc.clone();
        if let Some(instance) = next.instances.iter_mut().find(|instance| instance.id == id) {
            let operation_id = instance
                .current_operation
                .as_ref()
                .and_then(|operation| operation.get("id"))
                .cloned();
            instance.current_operation = None;
            match result {
                Ok(config) => {
                    if let Some(config) = config {
                        instance.applied_config = Some(config);
                    }
                    instance.status = if kind == "stop" { "stopped" } else { "running" }.into();
                    if kind == "stop" {
                        instance.container_id = None;
                    }
                    instance.error = None;
                    instance.retry_count = 0;
                    instance.last_result =
                        Some(json!({"operation_id":operation_id,"kind":kind,"success":true}));
                }
                Err(error) => {
                    let message = format!("{error:#}");
                    instance.status = "error".into();
                    instance.error = Some(message.clone());
                    instance.retry_count += 1;
                    instance.retry_after = now() + 2u64.pow(instance.retry_count.min(5));
                    instance.last_result = Some(
                        json!({"operation_id":operation_id,"kind":kind,"success":false,"error":message}),
                    );
                }
            }
        }
        if let Err(error) = self.persist(&mut data, next) {
            let message =
                format!("cannot persist operation result: {error:#}; outcome unconfirmed");
            data.config_error = Some(message.clone());
            // The worker may have changed, but the last durable snapshot has not
            // been confirmed. Retire the operation even in read-only mode.
            if let Some(instance) = data.doc.instances.iter_mut().find(|i| i.id == id) {
                let operation = instance.current_operation.take();
                instance.status = "unavailable".into();
                instance.runtime_error = Some(message.clone());
                instance.last_result = Some(json!({
                    "operation_id":operation.and_then(|op| op.get("id").cloned()),
                    "kind":kind,"success":false,"error":message
                }));
            }
        }
        Self::event(&mut data, format!("{id}: {kind} completed"));
    }

    pub async fn monitor(self: Shared) {
        loop {
            match docker::available().await {
                Err(error) => {
                    {
                        let mut cache = self.image_cache.lock().await;
                        cache.initialized = true;
                        cache.errors.clear();
                    }
                    let mut data = self.data.lock().await;
                    data.docker_error = Some(format!("{error:#}"));
                    data.docker_version = None;
                    for instance in &mut data.doc.instances {
                        if instance.current_operation.is_none() {
                            instance.status = "environment-unavailable".into();
                        }
                    }
                }
                Ok(version) => {
                    let (deployment, ids, blocked) = {
                        let mut data = self.data.lock().await;
                        data.docker_error = None;
                        data.docker_version = Some(version.trim().into());
                        (
                            data.doc.deployment_id.clone(),
                            data.doc
                                .instances
                                .iter()
                                .map(|instance| instance.id.clone())
                                .collect::<Vec<_>>(),
                            data.config_error.is_some(),
                        )
                    };
                    if !blocked {
                        self.refresh_images().await;
                        if let Err(error) = crate::testing::reap_stale(&self, &deployment).await {
                            let mut data = self.data.lock().await;
                            Self::event(
                                &mut data,
                                format!("interrupted client cleanup: {error:#}"),
                            );
                        }
                        for id in ids {
                            if let Err(error) = self.reconcile(&deployment, &id).await {
                                let mut data = self.data.lock().await;
                                if let Some(instance) = data
                                    .doc
                                    .instances
                                    .iter_mut()
                                    .find(|instance| instance.id == id)
                                {
                                    instance.status = "environment-unavailable".into();
                                    instance.runtime_error =
                                        Some(format!("cannot verify container state: {error:#}"));
                                }
                                Self::event(&mut data, format!("{id}: reconcile: {error:#}"));
                            }
                        }
                    }
                }
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }

    async fn reconcile(self: &Shared, deployment: &str, id: &str) -> Result<()> {
        let Ok(control) = self.settings.lock(&format!("control-{id}.lock")) else {
            return Ok(());
        };
        let role = {
            let data = self.data.lock().await;
            data.doc
                .instances
                .iter()
                .find(|instance| instance.id == id)
                .map(|instance| instance.role_id.clone())
        };
        let Some(role) = role else {
            return Ok(());
        };
        let resources = docker::active_service_resources(deployment, id, &role).await?;
        let running_check = {
            let data = self.data.lock().await;
            data.doc
                .instances
                .iter()
                .find(|instance| {
                    instance.id == id && instance.current_operation.is_none() && instance.enabled
                })
                .and_then(|instance| instance.applied_config.clone())
                .zip(
                    resources
                        .first()
                        .filter(|resource| docker::running(resource))
                        .and_then(|resource| {
                            docker::container_id(resource)
                                .ok()
                                .map(|cid| (resource, cid))
                        }),
                )
                .and_then(|(applied, (resource, cid))| {
                    docker::matches(resource, &applied).then_some((applied, cid))
                })
        };
        if let Some((applied, cid)) = running_check
            && let Err(error) = applied
                .reconcile_running(&self.settings, deployment, id, &cid)
                .await
        {
            let mut data = self.data.lock().await;
            if let Some(instance) = data
                .doc
                .instances
                .iter_mut()
                .find(|instance| instance.id == id && instance.current_operation.is_none())
            {
                instance.container_id = Some(cid);
                instance.status = "error".into();
                instance.runtime_error = Some(format!("runtime verification failed: {error:#}"));
            }
            drop(control);
            return Ok(());
        }
        let mut recover = None;
        {
            let mut data = self.data.lock().await;
            let instance = data
                .doc
                .instances
                .iter_mut()
                .find(|instance| instance.id == id)
                .context("instance not found")?;
            if instance.current_operation.is_some() {
                return Ok(());
            }
            instance.runtime_error = None;
            instance.container_id = resources
                .first()
                .and_then(|resource| docker::container_id(resource).ok());
            if let Some(resource) = resources
                .first()
                .filter(|resource| docker::running(resource))
            {
                if !instance.enabled {
                    instance.status = "error".into();
                    instance.error = Some(
                        "disabled instance has a residual running container; stop to clean up"
                            .into(),
                    );
                    return Ok(());
                }
                if let Some(applied) = &instance.applied_config
                    && docker::matches(resource, applied)
                {
                    instance.status = "running".into();
                    return Ok(());
                }
                instance.status = "error".into();
                instance.error = Some(
                    "container found without a matching successfully applied snapshot; explicit retry required"
                        .into(),
                );
                return Ok(());
            }
            if !instance.enabled {
                instance.status = if resources.is_empty() {
                    "stopped"
                } else {
                    "error"
                }
                .into();
                return Ok(());
            }
            if let Some(config) = &instance.applied_config {
                if instance.retry_count < 5 && now() >= instance.retry_after {
                    recover = Some(config.clone());
                    instance.status = "starting".into();
                    instance.current_operation =
                        Some(json!({"id":uuid::Uuid::new_v4(),"kind":"restore"}));
                } else if instance.retry_count >= 5 {
                    instance.status = "error".into();
                }
            } else {
                instance.status = "error".into();
                if instance.error.is_none() {
                    instance.error =
                        Some("no successful applied configuration; explicit start required".into());
                }
            }
        }
        if let Some(config) = recover {
            let result = self.execute(id, "restore", Some(config)).await;
            self.finish(id, "restore", result).await;
        }
        drop(control);
        Ok(())
    }

    pub async fn logs(&self, id: &str) -> Result<Vec<String>> {
        let (deployment, role, container_id, mut lines) = {
            let data = self.data.lock().await;
            let instance = data
                .doc
                .instances
                .iter()
                .find(|instance| instance.id == id)
                .ok_or_else(|| Failure::not_found("instance not found"))?;
            (
                data.doc.deployment_id.clone(),
                instance.role_id.clone(),
                instance.container_id.clone(),
                data.events
                    .iter()
                    .filter(|line| line.contains(&format!("{id}:")))
                    .cloned()
                    .collect::<Vec<_>>(),
            )
        };
        if let Some(expected) = container_id.as_deref() {
            match docker::cmd(&["inspect", expected]).await {
                Ok(raw) => {
                    if let Ok(resources) = serde_json::from_str::<Vec<Value>>(&raw)
                        && let Some(resource) = resources.first()
                        && resource["Id"].as_str() == Some(expected)
                        && docker::is_service_resource(resource, &deployment, id, &role)
                    {
                        match docker::cmd(&["logs", "--tail", "200", "--timestamps", expected])
                            .await
                        {
                            Ok(output) => lines.extend(
                                output
                                    .lines()
                                    .map(|line| line.chars().take(4096).collect::<String>()),
                            ),
                            Err(error) if error.to_string().contains("No such") => {}
                            Err(error) => lines.push(format!("Docker logs unavailable: {error:#}")),
                        }
                    }
                }
                Err(error) if error.to_string().contains("No such") => {}
                Err(error) => lines.push(format!("Docker logs unavailable: {error:#}")),
            }
        }
        if lines.len() > 250 {
            lines.drain(..lines.len() - 250);
        }
        Ok(lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn failed_final_save_retires_operation_without_reporting_success() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&dir).unwrap();
        let settings = Settings {
            config: dir.join("instances.json"),
            data: dir.clone(),
            listen: "127.0.0.1:0".into(),
            images: crate::protocols::MODULES
                .iter()
                .filter_map(|m| {
                    m.image()
                        .map(|(_, default)| (m.entry.role_id, default.into()))
                })
                .collect(),
        };
        let manager = Manager::new(settings);
        manager.data.lock().await.doc.instances[0].current_operation =
            Some(json!({"id":"pending","kind":"stop"}));
        std::fs::remove_file(&manager.settings.config).unwrap();
        std::fs::create_dir(&manager.settings.config).unwrap();
        manager.finish("http-demo", "stop", Ok(None)).await;
        let data = manager.data.lock().await;
        let view = data.doc.instances[0].view();
        assert!(Manager::writable(&data).is_err());
        assert_eq!(view["status"], "unavailable");
        assert_eq!(view["last_result"]["operation_id"], "pending");
        assert_eq!(view["last_result"]["success"], false);
        assert!(view["current_operation"].is_null());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn cached_image_errors_serves_cached_results_without_reprobing() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&dir).unwrap();
        let settings = Settings {
            config: dir.join("instances.json"),
            data: dir.clone(),
            listen: "127.0.0.1:0".into(),
            images: crate::protocols::MODULES
                .iter()
                .filter_map(|m| {
                    m.image()
                        .map(|(_, default)| (m.entry.role_id, default.into()))
                })
                .collect(),
        };
        let manager = Manager::new(settings);
        {
            let mut cache = manager.image_cache.lock().await;
            cache.initialized = true;
            cache
                .errors
                .insert("http_server", "missing image".to_owned());
        }
        let errors = manager.cached_image_errors().await;
        assert_eq!(
            errors.get("http_server").map(String::as_str),
            Some("missing image")
        );
        assert!(!errors.contains_key("bfd_peer"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
