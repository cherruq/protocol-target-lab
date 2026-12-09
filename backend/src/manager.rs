use crate::{
    docker,
    model::{Document, ProtocolConfig},
    storage::{self, Settings},
};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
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
    pub tests: std::collections::HashMap<String, crate::testing::TestRun>,
}
pub struct Manager {
    pub arp_workspace: crate::arp_client::workspace::Workspace,
    pub http_client: std::sync::Arc<crate::http_client::workspace::Workspace>,
    pub settings: Settings,
    pub data: Mutex<Data>,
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
    pub(crate) async fn control(&self) -> Result<std::fs::File> {
        // A read-only reconcile briefly owns the same resource lock. Allow it
        // to finish without surfacing random conflicts for ordinary UI saves.
        for _ in 0..20 {
            if let Ok(lock) = self.settings.lock("control.lock") {
                return Ok(lock);
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        self.settings.lock("control.lock")
    }
    pub fn new(settings: Settings) -> Self {
        let http_client = crate::http_client::workspace::Workspace::new(&settings.data);
        let (doc, error) = match storage::load(&settings) {
            Ok(d) => (d, None),
            Err(e) => (
                Document {
                    schema_version: 1,
                    deployment_id: String::new(),
                    instances: vec![],
                },
                Some(format!("{e:#}")),
            ),
        };
        Self {
            arp_workspace: crate::arp_client::workspace::Workspace::new(&settings.data),
            http_client,
            settings,
            data: Mutex::new(Data {
                doc,
                config_error: error,
                docker_error: Some("Connecting to Docker".into()),
                docker_version: None,
                events: VecDeque::new(),
                tests: crate::testing::empty_results(),
            }),
            session_id: uuid::Uuid::new_v4().to_string(),
        }
    }
    pub fn writable(d: &Data) -> Result<()> {
        if let Some(e) = &d.config_error {
            bail!("configuration is read-only: {e}");
        }
        Ok(())
    }
    pub fn persist(&self, d: &mut Data, mut next: Document) -> Result<()> {
        Self::writable(d)?;
        next.schema_version = crate::model::DOCUMENT_VERSION;
        next.validate()?;
        storage::save(&self.settings.config, &next)?;
        d.doc = next;
        Ok(())
    }
    pub fn event(d: &mut Data, message: String) {
        println!(
            "{}",
            json!({"source":"manager","time":now(),"message":message})
        );
        d.events.push_back(format!("[manager] {} {message}", now()));
        while d.events.len() > 100 {
            d.events.pop_front();
        }
    }
    pub async fn save_config(&self, id: &str, config: ProtocolConfig) -> Result<Value> {
        let _control = self.control().await?;
        let mut d = self.data.lock().await;
        let mut next = d.doc.clone();
        let i = next
            .instances
            .iter_mut()
            .find(|i| i.id == id)
            .context("instance not found")?;
        if config.role_id() != i.protocol_id {
            bail!("config.protocol: configuration does not match workspace protocol");
        }
        i.config = config;
        let view = i.view();
        self.persist(&mut d, next)?;
        Ok(view)
    }
    pub async fn patch_config(&self, id: &str, patch: Value) -> Result<Value> {
        let _control = self.control().await?;
        let mut d = self.data.lock().await;
        let mut next = d.doc.clone();
        let instance = next
            .instances
            .iter_mut()
            .find(|i| i.id == id)
            .context("instance not found")?;
        instance.config = instance.config.patch(patch)?;
        let view = instance.view();
        self.persist(&mut d, next)?;
        Ok(view)
    }
    pub async fn begin(self: &Shared, id: &str, kind: &str) -> Result<String> {
        let control = self.control().await?;
        let operation = uuid::Uuid::new_v4().to_string();
        let arp_gate;
        {
            let mut d = self.data.lock().await;
            let mut next = d.doc.clone();
            let i = next
                .instances
                .iter_mut()
                .find(|i| i.id == id)
                .context("instance not found")?;
            if i.current_operation.is_some() {
                bail!("instance operation already in progress");
            }
            arp_gate = if i.protocol_id == "arp-client" {
                if kind != "stop" && !i.enabled {
                    bail!(
                        "legacy ARP instance already stopped. Use the ARP Client request workspace."
                    );
                }
                Some(self.arp_workspace.acquire()?)
            } else {
                None
            };
            if kind != "stop" {
                i.config.validate()?;
            }
            // Intent is durable before changing any Docker resource.
            i.enabled = kind != "stop";
            i.current_operation = Some(json!({"id":operation,"kind":kind}));
            i.status = if kind == "stop" {
                "stopping"
            } else {
                "starting"
            }
            .into();
            i.retry_count = 0;
            self.persist(&mut d, next)?;
        }
        let manager = self.clone();
        let id = id.to_owned();
        let kind = kind.to_owned();
        tokio::spawn(async move {
            let _control = control;
            let _arp_gate = arp_gate;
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
            let d = self.data.lock().await;
            Self::writable(&d)?;
            (
                d.doc.deployment_id.clone(),
                d.doc
                    .instances
                    .iter()
                    .find(|i| i.id == id)
                    .context("instance not found")?
                    .clone(),
            )
        };
        let resources = docker::owned(&deployment, Some(id)).await?;
        if resources.len() > 1 {
            bail!("multiple owned resources found; refusing ambiguous automatic cleanup");
        }
        if kind == "stop" {
            for v in resources {
                docker::remove(&v, &deployment, id).await?;
            }
            if let ProtocolConfig::Igmp(c) =
                instance.applied_config.as_ref().unwrap_or(&instance.config)
            {
                crate::igmp_link::stop_link(&self.settings, &deployment, id, c).await?;
                crate::igmp_link::cleanup_empty(&deployment, id, true).await?;
            }
            if instance.config.asset_id() == "custom-ethernet" {
                crate::custom_l2::cleanup_empty(&deployment, id, true).await?;
            }
            if instance.config.asset_id() == "profinet" {
                crate::profinet_link::cleanup_empty(&self.settings, &deployment, id, true).await?;
            }
            if instance.config.asset_id() == "mpls" {
                crate::mpls_l2::cleanup_empty(&deployment, id, true).await?;
            }
            if instance.config.asset_id() == "arp-client" {
                crate::l2::cleanup_empty(&deployment, id, true).await?;
            }
            return Ok(None);
        }
        let config = restore.unwrap_or(instance.config.clone());
        config.validate()?;
        // Resolve image before stopping an existing service; start never pulls.
        let prepared_image =
            docker::prepare_image(self.settings.image_for(config.asset_id()), &config)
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
                    .is_none_or(|c| !docker::matches(existing, c))
            {
                bail!(
                    "owned container configuration drift; refusing to stop an unrecognized resource"
                );
            }
        }
        let own_endpoint = resources
            .first()
            .filter(|v| docker::running(v))
            .and(instance.applied_config.as_ref());
        let igmp_old = instance.applied_config.as_ref().and_then(|c| {
            if let ProtocolConfig::Igmp(c) = c {
                Some(c)
            } else {
                None
            }
        });
        let igmp_restore_running = resources.first().is_some_and(docker::running);
        let compilation = if let ProtocolConfig::Profinet(c) = &config {
            let old = own_endpoint.and_then(|o| {
                if let ProtocolConfig::Profinet(c) = o {
                    Some(c)
                } else {
                    None
                }
            });
            crate::profinet_link::preflight(
                &self.settings,
                &deployment,
                id,
                c,
                old,
                resources.first().and_then(|v| v["Id"].as_str()),
            )
            .await?;
            None
        } else if let ProtocolConfig::Igmp(c) = &config {
            crate::igmp_link::preflight(
                &self.settings,
                &deployment,
                id,
                c,
                igmp_old,
                resources.first().and_then(|v| v["Id"].as_str()),
            )
            .await?;
            None
        } else if let ProtocolConfig::Mpls(c) = &config {
            let old = own_endpoint.and_then(|o| {
                if let ProtocolConfig::Mpls(c) = o {
                    Some(c)
                } else {
                    None
                }
            });
            crate::mpls_l2::preflight(
                &deployment,
                id,
                c,
                old,
                resources.first().and_then(|v| v["Id"].as_str()),
            )
            .await?;
            None
        } else if let ProtocolConfig::CustomEthernet(c) = &config {
            let old = own_endpoint.and_then(|o| {
                if let ProtocolConfig::CustomEthernet(c) = o {
                    Some(c)
                } else {
                    None
                }
            });
            Some(
                crate::custom_l2::preflight(
                    &deployment,
                    id,
                    c,
                    old,
                    resources.first().and_then(|v| v["Id"].as_str()),
                    &prepared_image,
                    &self.session_id,
                )
                .await?,
            )
        } else {
            docker::preflight_port(
                &config,
                own_endpoint,
                resources.first().and_then(|v| v["Id"].as_str()),
                &deployment,
                id,
            )
            .await?;
            None
        };
        for v in &resources {
            docker::remove(v, &deployment, id).await?;
        }
        let container = if let ProtocolConfig::Profinet(c) = &config {
            crate::profinet_link::start(&self.settings, &deployment, id, c, &prepared_image).await?
        } else if let ProtocolConfig::Igmp(c) = &config {
            let attempt = async {
                if let Some(old) = igmp_old.filter(|old| old.link != c.link) {
                    crate::igmp_link::stop_link(&self.settings, &deployment, id, old).await?;
                }
                let ctx =
                    crate::igmp_link::prepare_start(&self.settings, &deployment, id, c).await?;
                let cid =
                    docker::start(&deployment, id, &config, &prepared_image, None, Some(&ctx))
                        .await?;
                let ready = async {
                    let mut last = String::new();
                    for _ in 0..40 {
                        match docker::probe_owned(&self.settings, &deployment, id, &cid, &config)
                            .await
                        {
                            Ok(()) => return Ok(()),
                            Err(e) => last = format!("{e:#}"),
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                    bail!("IGMP native membership readiness failed: {last}")
                }
                .await;
                if let Err(e) = ready {
                    for v in docker::owned(&deployment, Some(id)).await? {
                        if docker::container_id(&v)? == cid {
                            docker::remove(&v, &deployment, id).await?;
                        }
                    }
                    return Err(e);
                }
                Ok(cid)
            }
            .await;
            match attempt {
                Ok(cid) => {
                    crate::igmp_link::cleanup_empty(&deployment, id, false).await?;
                    self.record_container(id, cid).await;
                    return Ok(Some(config));
                }
                Err(primary) => {
                    let rollback = async {
                        // Membership holders must be gone before deleting the native link,
                        // including when the first exact-candidate removal failed.
                        for v in docker::owned(&deployment,Some(id)).await? {
                            if !docker::matches(&v,&config) { bail!("candidate cleanup identity drift; native link preserved"); }
                            docker::remove(&v,&deployment,id).await?;
                        }
                        crate::igmp_link::stop_link(&self.settings,&deployment,id,c).await?;
                        crate::igmp_link::cleanup_empty(&deployment,id,false).await?;
                        if let Some(old) = igmp_old.filter(|_| igmp_restore_running) {
                            let ctx = crate::igmp_link::prepare_start(&self.settings,&deployment,id,old).await?;
                            let old_config: ProtocolConfig=old.clone().into();
                            let old_image=resources.first().and_then(|v|v["Image"].as_str()).context("old IGMP immutable image missing")?;
                            let cid=docker::start(&deployment,id,&old_config,old_image,None,Some(&ctx)).await?;
                            let mut last=String::new();
                            for _ in 0..40 {
                                match docker::probe_owned(&self.settings,&deployment,id,&cid,&old_config).await {
                                    Ok(()) => { self.record_container(id,cid.clone()).await; return Ok(format!("old applied membership restored with new source CID {cid}; PID/boot may change")); },
                                    Err(e) => last=format!("{e:#}"),
                                }
                                tokio::time::sleep(Duration::from_millis(100)).await;
                            }
                            bail!("rollback membership not ready: {last}");
                        }
                        Ok("no previously running applied source to restore".into())
                    }.await;
                    bail!(
                        "IGMP commit failed: {primary:#}; rollback: {}",
                        match rollback {
                            Ok(s) => s,
                            Err(e) => format!("failed: {e:#}"),
                        }
                    );
                }
            }
        } else {
            docker::start(
                &deployment,
                id,
                &config,
                &prepared_image,
                compilation.as_ref(),
                None,
            )
            .await?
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
                        if instance.config.asset_id() == "custom-ethernet" {
                            crate::custom_l2::cleanup_empty(&deployment, id, false).await?;
                        }
                        if instance.config.asset_id() == "mpls" {
                            crate::mpls_l2::cleanup_empty(&deployment, id, false).await?;
                        }
                        if instance.config.asset_id() == "arp-client" {
                            crate::l2::cleanup_empty(&deployment, id, false).await?;
                        }
                        self.record_container(id, container.clone()).await;
                        return Ok(Some(config));
                    }
                    break;
                }
                Err(e) => ready_error = e.to_string(),
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        // Roll back only the exact resource created by this operation.
        for v in docker::owned(&deployment, Some(id)).await? {
            if docker::container_id(&v)? == container {
                docker::remove(&v, &deployment, id).await?;
            }
        }
        bail!("Protocol readiness failed: {ready_error}")
    }
    async fn record_container(&self, id: &str, container: String) {
        let mut d = self.data.lock().await;
        if let Some(i) = d.doc.instances.iter_mut().find(|i| i.id == id) {
            i.container_id = Some(container);
        }
    }
    async fn finish(&self, id: &str, kind: &str, result: Result<Option<ProtocolConfig>>) {
        let mut result = result;
        if result.is_err() {
            let d = self.data.lock().await;
            let raw = d
                .doc
                .instances
                .iter()
                .any(|i| i.id == id && i.config.asset_id() == "arp-client");
            let custom = d
                .doc
                .instances
                .iter()
                .any(|i| i.id == id && i.config.asset_id() == "custom-ethernet");
            let profinet = d
                .doc
                .instances
                .iter()
                .any(|i| i.id == id && i.config.asset_id() == "profinet");
            let mpls = d
                .doc
                .instances
                .iter()
                .any(|i| i.id == id && i.config.asset_id() == "mpls");
            let deployment = d.doc.deployment_id.clone();
            drop(d);
            if custom
                && let Err(cleanup) = crate::custom_l2::cleanup_empty(&deployment, id, false).await
            {
                let primary = result.as_ref().err().unwrap();
                result = Err(anyhow::anyhow!(
                    "{primary:#}; owned custom dependency cleanup failed: {cleanup:#}"
                ));
            }
            if profinet
                && let Err(cleanup) =
                    crate::profinet_link::cleanup_empty(&self.settings, &deployment, id, false)
                        .await
            {
                let primary = result.as_ref().err().unwrap();
                result = Err(anyhow::anyhow!(
                    "{primary:#}; PROFINET dependency cleanup failed: {cleanup:#}"
                ));
            }
            if mpls
                && let Err(cleanup) = crate::mpls_l2::cleanup_empty(&deployment, id, false).await
            {
                let primary = result.as_ref().err().unwrap();
                result = Err(anyhow::anyhow!(
                    "{primary:#}; owned MPLS dependency cleanup failed: {cleanup:#}"
                ));
            }
            if raw && let Err(cleanup) = crate::l2::cleanup_empty(&deployment, id, false).await {
                let primary = result.as_ref().err().unwrap();
                result = Err(anyhow::anyhow!(
                    "{primary:#}; owned dependency cleanup failed: {cleanup:#}"
                ));
            }
        }
        let mut d = self.data.lock().await;
        let mut next = d.doc.clone();
        if let Some(i) = next.instances.iter_mut().find(|i| i.id == id) {
            let operation_id = i
                .current_operation
                .as_ref()
                .and_then(|op| op.get("id"))
                .cloned();
            i.current_operation = None;
            match result {
                Ok(config) => {
                    if let Some(c) = config {
                        i.applied_config = Some(c);
                    }
                    i.status = if kind == "stop" { "stopped" } else { "running" }.into();
                    if kind == "stop" {
                        i.container_id = None;
                    }
                    i.error = None;
                    i.retry_count = 0;
                    i.last_result =
                        Some(json!({"operation_id":operation_id,"kind":kind,"success":true}));
                }
                Err(e) => {
                    let message = format!("{e:#}");
                    i.status = "error".into();
                    i.error = Some(message.clone());
                    i.retry_count += 1;
                    i.retry_after = now() + 2u64.pow(i.retry_count.min(5));
                    i.last_result = Some(
                        json!({"operation_id":operation_id,"kind":kind,"success":false,"error":message}),
                    );
                }
            }
        }
        if let Err(e) = self.persist(&mut d, next) {
            d.config_error = Some(format!("cannot persist operation result: {e:#}"));
        }
        Self::event(&mut d, format!("{id}: {kind} completed"));
    }
    pub async fn monitor(self: Shared) {
        let mut arp_reaped = false;
        loop {
            match docker::available().await {
                Err(e) => {
                    let mut d = self.data.lock().await;
                    d.docker_error = Some(format!("{e:#}"));
                    d.docker_version = None;
                    for i in &mut d.doc.instances {
                        if i.current_operation.is_none() {
                            i.status = "environment-unavailable".into();
                        }
                    }
                }
                Ok(version) => {
                    let (deployment, ids, blocked) = {
                        let mut d = self.data.lock().await;
                        d.docker_error = None;
                        d.docker_version = Some(version.trim().into());
                        (
                            d.doc.deployment_id.clone(),
                            d.doc
                                .instances
                                .iter()
                                .map(|i| i.id.clone())
                                .collect::<Vec<_>>(),
                            d.config_error.is_some(),
                        )
                    };
                    if !blocked {
                        if let Err(e) = crate::testing::reap_stale(&self, &deployment).await {
                            let mut d = self.data.lock().await;
                            Self::event(&mut d, format!("interrupted client cleanup: {e:#}"));
                        }
                        if !arp_reaped
                            && !ids.contains(&crate::arp_client::source::task_instance(&deployment))
                            && let Ok(_gate) = self.arp_workspace.acquire()
                        {
                            match crate::arp_client::source::cleanup(&deployment).await {
                                Ok(()) => arp_reaped = true,
                                Err(e) => {
                                    let mut d = self.data.lock().await;
                                    Self::event(
                                        &mut d,
                                        format!("interrupted ARP task cleanup: {e:#}"),
                                    );
                                }
                            }
                        }
                        for id in ids {
                            if let Err(e) = self.reconcile(&deployment, &id).await {
                                let mut d = self.data.lock().await;
                                if let Some(i) = d.doc.instances.iter_mut().find(|i| i.id == id) {
                                    i.status = "environment-unavailable".into();
                                    i.runtime_error =
                                        Some(format!("cannot verify container state: {e:#}"));
                                }
                                Self::event(&mut d, format!("{id}: reconcile: {e:#}"));
                            }
                        }
                    }
                }
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
    async fn reconcile(self: &Shared, deployment: &str, id: &str) -> Result<()> {
        let Ok(control) = self.settings.lock("control.lock") else {
            return Ok(());
        };
        let resources = docker::owned(deployment, Some(id)).await?;
        let igmp_sample = {
            let d = self.data.lock().await;
            d.doc
                .instances
                .iter()
                .find(|i| i.id == id && i.current_operation.is_none() && i.enabled)
                .and_then(|i| i.applied_config.as_ref())
                .and_then(|c| {
                    if let ProtocolConfig::Igmp(c) = c {
                        Some(c.clone())
                    } else {
                        None
                    }
                })
        };
        if let (Some(c), Some(v)) = (
            igmp_sample,
            resources.first().filter(|v| docker::running(v)),
        ) && docker::matches(v, &c.clone().into())
            && let Err(e) = crate::igmp_link::snapshot(
                &self.settings,
                deployment,
                id,
                &docker::container_id(v)?,
                &c,
            )
            .await
        {
            let mut d = self.data.lock().await;
            if let Some(i) = d.doc.instances.iter_mut().find(|i| i.id == id) {
                i.status = "error".into();
                i.runtime_error = Some(format!(
                    "IGMP native membership/link verification failed: {e:#}"
                ));
            }
            return Ok(());
        }
        let pn_sample = {
            let d = self.data.lock().await;
            d.doc
                .instances
                .iter()
                .find(|i| i.id == id && i.current_operation.is_none() && i.enabled)
                .and_then(|i| i.applied_config.as_ref())
                .and_then(|c| {
                    if let ProtocolConfig::Profinet(c) = c {
                        Some(c.clone())
                    } else {
                        None
                    }
                })
        };
        if let (Some(c), Some(v)) = (pn_sample, resources.first().filter(|v| docker::running(v)))
            && docker::matches(v, &c.clone().into())
            && let Err(e) = crate::profinet_link::snapshot(
                &self.settings,
                deployment,
                id,
                &docker::container_id(v)?,
                &c,
            )
            .await
        {
            let mut d = self.data.lock().await;
            if let Some(i) = d.doc.instances.iter_mut().find(|i| i.id == id) {
                i.status = "error".into();
                i.runtime_error = Some(format!(
                    "PROFINET native/node/network verification failed: {e:#}"
                ));
            }
            return Ok(());
        }
        let mut recover = None;
        {
            let mut d = self.data.lock().await;
            let i = d
                .doc
                .instances
                .iter_mut()
                .find(|i| i.id == id)
                .context("instance not found")?;
            if i.current_operation.is_some() {
                return Ok(());
            }
            i.runtime_error = None;
            i.container_id = resources.first().and_then(|v| docker::container_id(v).ok());
            if resources.len() > 1 {
                i.status = "error".into();
                i.error = Some("multiple owned containers found".into());
                return Ok(());
            }
            if let Some(v) = resources.first().filter(|v| docker::running(v)) {
                if !i.enabled {
                    i.status = "error".into();
                    i.error = Some(
                        "disabled instance has a residual running container; stop to clean up"
                            .into(),
                    );
                    return Ok(());
                }
                if let Some(applied) = &i.applied_config
                    && docker::matches(v, applied)
                {
                    i.status = "running".into();
                    // Preserve explicit failed-operation diagnostics until a successful retry.
                    return Ok(());
                }
                i.status = "error".into();
                i.error = Some("container found without a matching successfully applied snapshot; explicit retry required".into());
                return Ok(());
            }
            if !i.enabled {
                i.status = if resources.is_empty() {
                    "stopped"
                } else {
                    "error"
                }
                .into();
                return Ok(());
            }
            if let Some(config) = &i.applied_config {
                if i.retry_count < 5 && now() >= i.retry_after {
                    recover = Some(config.clone());
                    i.status = "starting".into();
                    i.current_operation = Some(json!({"id":uuid::Uuid::new_v4(),"kind":"restore"}));
                } else if i.retry_count >= 5 {
                    i.status = "error".into();
                }
            } else {
                i.status = "error".into();
                if i.error.is_none() {
                    i.error =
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
        let (deployment, active_arp_task, mut lines) = {
            let d = self.data.lock().await;
            let i = d
                .doc
                .instances
                .iter()
                .find(|i| i.id == id)
                .context("instance not found")?;
            let task = crate::arp_client::source::task_instance(&d.doc.deployment_id);
            let active_arp_task = (i.protocol_id == "arp-client"
                && !i.enabled
                && i.container_id.is_none()
                && !d.doc.instances.iter().any(|instance| instance.id == task))
            .then_some(task);
            (
                d.doc.deployment_id.clone(),
                active_arp_task,
                d.events
                    .iter()
                    .filter(|l| l.contains(&format!("{id}:")))
                    .cloned()
                    .collect::<Vec<_>>(),
            )
        };
        let source = active_arp_task.as_deref().unwrap_or(id);
        match docker::owned(&deployment, Some(source)).await {
            Ok(resources) => {
                if let Some(v) = resources.first().filter(|v| {
                    active_arp_task.is_none()
                        || (resources.len() == 1
                            && v["Config"]["Labels"][crate::arp_client::source::TASK_LABEL] == "1")
                }) {
                    let cid = docker::container_id(v)?;
                    let output =
                        docker::cmd(&["logs", "--tail", "200", "--timestamps", &cid]).await?;
                    lines.extend(
                        output
                            .lines()
                            .map(|s| s.chars().take(4096).collect::<String>()),
                    );
                }
            }
            Err(e) => lines.push(format!("Docker logs unavailable: {e:#}")),
        }
        if lines.len() > 250 {
            lines.drain(..lines.len() - 250);
        }
        Ok(lines)
    }
}
