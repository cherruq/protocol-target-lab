use super::{
    config::{ArpClientConfig, CASES, PATH},
    form_file, link, read_form,
    request::{self, Form},
    save_form,
    source::{self, Round, RoundStatus, Source},
};
use anyhow::{Result, bail};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{Mutex, Notify, OwnedMutexGuard};
use uuid::Uuid;

#[derive(Debug)]
pub struct Failure {
    pub(crate) code: &'static str,
    pub(crate) message: String,
}

impl Failure {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Running,
    Stopping,
    Stopped,
    Completed,
    Failed,
}

impl Status {
    fn active(self) -> bool {
        matches!(self, Self::Running | Self::Stopping)
    }
}

#[derive(Clone, Serialize)]
pub struct Run {
    #[serde(skip)]
    generation: Uuid,
    durability_unconfirmed: bool,
    status: Status,
    count: u16,
    started: u16,
    sent: u16,
    in_flight: bool,
    attempts: Vec<Round>,
    error: Option<String>,
    #[serde(skip)]
    changed: Arc<Notify>,
}

impl Run {
    fn new(generation: Uuid, durability_unconfirmed: bool, count: u16) -> Self {
        Self {
            generation,
            durability_unconfirmed,
            status: Status::Running,
            count,
            started: 0,
            sent: 0,
            in_flight: false,
            attempts: Vec::new(),
            error: None,
            changed: Arc::new(Notify::new()),
        }
    }

    fn record(&mut self, round: Round) {
        self.sent += u16::from(round.sent == Some(true));
        self.in_flight = false;
        self.attempts.push(round);
    }
}

#[derive(Clone, Serialize)]
pub struct VerificationRun {
    pub id: String,
    pub method: String,
    pub path: String,
    pub status: String,
    pub started_at: u64,
    pub finished_at: Option<u64>,
    pub source_container_id: String,
    pub applied_config: ArpClientConfig,
    pub report: Option<Value>,
    pub error: Option<String>,
    pub cleanup_complete: bool,
    #[serde(skip)]
    cancel: Arc<Notify>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

struct State {
    last_form: Option<Form>,
    storage_error: bool,
    current: Option<Run>,
    verification: Option<VerificationRun>,
}

pub struct Workspace {
    file: PathBuf,
    deployment: String,
    image: String,
    state: Mutex<State>,
    gate: Arc<Mutex<()>>,
}

impl Workspace {
    pub fn for_deployment(folder: &Path, deployment: String, image: String) -> Arc<Self> {
        let file = folder.join(form_file());
        let loaded = if deployment.is_empty() {
            Ok(None)
        } else {
            read_form(&file)
        };
        let storage_error = loaded.is_err();
        Arc::new(Self {
            file,
            deployment,
            image,
            gate: Arc::new(Mutex::new(())),
            state: Mutex::new(State {
                last_form: loaded.ok().flatten(),
                storage_error,
                current: None,
                verification: None,
            }),
        })
    }

    pub fn spawn_startup_reaper(self: &Arc<Self>) {
        if self.deployment.is_empty() {
            return;
        }
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let weak = Arc::downgrade(self);
        handle.spawn(async move {
            loop {
                let Some(ws) = weak.upgrade() else {
                    return;
                };
                if crate::docker::available().await.is_ok()
                    && let Ok(_gate) = ws.acquire()
                    && source::cleanup(&ws.deployment).await.is_ok()
                {
                    return;
                }
                drop(ws);
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
    }

    pub fn busy(&self) -> bool {
        self.gate.try_lock().is_err()
    }

    pub fn protocol_status(&self) -> &'static str {
        let Ok(state) = self.state.try_lock() else {
            return "checking";
        };
        if let Some(run) = state.current.as_ref() {
            match run.status {
                Status::Running => return "sending",
                Status::Stopping => return "stopping",
                _ => {}
            }
        }
        if state
            .verification
            .as_ref()
            .is_some_and(|v| v.status == "running")
        {
            return "checking";
        }
        if self.gate.try_lock().is_err() {
            return "checking";
        }
        "ready"
    }

    fn acquire(&self) -> Result<OwnedMutexGuard<()>, Failure> {
        self.gate
            .clone()
            .try_lock_owned()
            .map_err(|_| Failure::new("busy", "ARP Client 已有正在执行的请求或验证任务。"))
    }

    pub async fn snapshot(&self, session: &str) -> Value {
        let state = self.state.lock().await;
        json!({
            "session_id": session,
            "limits": request::limits(),
            "last_form": state.last_form,
            "storage_error": state.storage_error,
            "current": state.current,
            "busy": self.busy(),
            "verification": state.verification,
        })
    }

    pub async fn verification_status(&self, session: &str) -> Value {
        let state = self.state.lock().await;
        let mut result = json!({
            "cases": CASES,
            "paths": [PATH],
            "current": state.verification,
            "session_id": session,
        });
        let labels = crate::descriptions::case_labels(super::MODULE.entry.role_id);
        if let Some(labels) = labels.as_object()
            && !labels.is_empty()
        {
            result["case_labels"] = Value::Object(labels.clone());
        }
        result
    }

    pub async fn submit(self: &Arc<Self>, form: Form) -> Result<bool, Failure> {
        let workspace = self.clone();
        tokio::spawn(async move { workspace.commit_send(form).await })
            .await
            .map_err(|_| Failure::new("submission_failed", "无法受理 ARP Client 请求。"))?
    }

    async fn commit_send(self: Arc<Self>, form: Form) -> Result<bool, Failure> {
        let gate = self.acquire()?;
        let config = form
            .worker_config()
            .map_err(|err| Failure::new("invalid_input", format!("{err:#}")))?;
        if self.deployment.is_empty() {
            return Err(Failure::new(
                "configuration_unavailable",
                "当前部署配置不可用。",
            ));
        }
        if let Err(error) = source::cleanup(&self.deployment).await {
            return Err(Failure::new(
                "transport_unavailable",
                format!("ARP Client 容器环境或历史资源清理不可用：{error:#}"),
            ));
        }
        let worker =
            match Source::start(&self.image, &self.deployment, &config, Some(form.count)).await {
                Ok(worker) => worker,
                Err(error) => {
                    let _ = source::cleanup(&self.deployment).await;
                    return Err(Failure::new(
                        "transport_unavailable",
                        format!("ARP Client 执行容器启动失败：{error:#}"),
                    ));
                }
            };
        let file = self.file.clone();
        let stored = form.clone();
        let saved =
            tokio::task::spawn_blocking(move || save_form(&file, stored, std::fs::File::sync_all))
                .await;
        let durable = match saved {
            Ok(Ok(durable)) => durable,
            _ => {
                let _ = source::cleanup(&self.deployment).await;
                return Err(Failure::new(
                    "save_failed",
                    "保存最近请求参数失败，任务未受理。",
                ));
            }
        };
        let generation = Uuid::new_v4();
        let count = form.count;
        let interval = form.interval_ms;
        {
            let mut state = self.state.lock().await;
            state.last_form = Some(form);
            state.storage_error = false;
            state.current = Some(Run::new(generation, !durable, count));
        }
        tokio::spawn(async move {
            let _gate = gate;
            self.run_send(generation, worker, config, count, interval)
                .await;
        });
        Ok(!durable)
    }

    async fn run_send(
        &self,
        id: Uuid,
        worker: Source,
        config: ArpClientConfig,
        count: u16,
        interval: u32,
    ) {
        let execution = self.run_rounds(id, &worker, &config, count, interval).await;
        let cleanup = source::cleanup(&self.deployment).await;
        let mut state = self.state.lock().await;
        let Some(run) = state.current.as_mut().filter(|r| r.generation == id) else {
            return;
        };
        run.in_flight = false;
        if let Err(error) = cleanup {
            run.error = Some(match execution {
                Ok(()) => format!("ARP 资源清理失败：{error:#}"),
                Err(execution) => format!("{execution:#}，ARP 资源清理失败：{error:#}"),
            });
            run.status = Status::Failed;
        } else if let Err(error) = execution {
            run.error = Some(format!("{error:#}"));
            run.status = Status::Failed;
        } else if run.status == Status::Stopping {
            run.status = Status::Stopped;
        } else {
            run.status = Status::Completed;
        }
    }

    async fn run_rounds(
        &self,
        id: Uuid,
        worker: &Source,
        config: &ArpClientConfig,
        count: u16,
        interval: u32,
    ) -> Result<()> {
        for number in 1..=count {
            {
                let mut state = self.state.lock().await;
                let Some(run) = state.current.as_mut().filter(|r| r.generation == id) else {
                    return Ok(());
                };
                if run.status == Status::Stopping {
                    return Ok(());
                }
                run.started = number;
                run.in_flight = true;
            }
            let round = execute_round(worker, number, config.timeout_ms).await;
            let error = (round.status == RoundStatus::SendError)
                .then(|| round.error.clone().unwrap_or_else(|| "ARP 发帧失败".into()));
            let changed = {
                let mut state = self.state.lock().await;
                let Some(run) = state.current.as_mut().filter(|r| r.generation == id) else {
                    return Ok(());
                };
                run.record(round);
                if let Some(error) = error {
                    bail!("{error}");
                }
                if run.status == Status::Stopping {
                    return Ok(());
                }
                run.changed.clone()
            };
            if number < count {
                tokio::select! {
                    _ = changed.notified() => {},
                    _ = tokio::time::sleep(Duration::from_millis(interval.into())) => {},
                }
            }
        }
        Ok(())
    }

    pub async fn stop_current(&self) -> bool {
        let mut state = self.state.lock().await;
        let Some(run) = state.current.as_mut().filter(|run| run.status.active()) else {
            return false;
        };
        if run.status == Status::Running {
            run.status = Status::Stopping;
            run.changed.notify_one();
        }
        true
    }

    pub async fn begin_verification(
        self: &Arc<Self>,
        method: String,
        form: Option<Form>,
        session_id: String,
    ) -> Result<String, Failure> {
        let workspace = self.clone();
        tokio::spawn(async move {
            workspace
                .commit_verification(method, form, session_id)
                .await
        })
        .await
        .map_err(|_| Failure::new("verification_failed", "无法启动 ARP 验证任务。"))?
    }

    async fn commit_verification(
        self: Arc<Self>,
        method: String,
        form: Option<Form>,
        session_id: String,
    ) -> Result<String, Failure> {
        let gate = self.acquire()?;
        if self.deployment.is_empty() {
            return Err(Failure::new(
                "configuration_unavailable",
                "当前部署配置不可用。",
            ));
        }
        let chosen_form = if let Some(form) = form {
            form
        } else {
            let saved = self.state.lock().await.last_form.clone();
            saved.unwrap_or_else(|| Form::from_config(&ArpClientConfig::default()))
        };
        let config = chosen_form
            .worker_config()
            .map_err(|err| Failure::new("invalid_input", format!("{err:#}")))?;
        config.peer_mac().map_err(|_| {
            Failure::new(
                "invalid_input",
                "ARP 验证需要显式提供对端 MAC（server_mac）。",
            )
        })?;
        config
            .test_budget(&method)
            .map_err(|err| Failure::new("invalid_input", format!("{err:#}")))?;
        if !config.link.is_bridge() {
            link::host_interface(&config, true)
                .await
                .map_err(|err| Failure::new("invalid_input", format!("{err:#}")))?;
        }
        if let Err(error) = source::cleanup(&self.deployment).await {
            return Err(Failure::new(
                "transport_unavailable",
                format!("ARP 验证前清理资源失败：{error:#}"),
            ));
        }
        let task_instance = source::task_instance(&self.deployment);
        let startup = async {
            let source = Source::start(&self.image, &self.deployment, &config, None).await?;
            link::client_preflight(
                &self.deployment,
                &task_instance,
                &source.container_id,
                &config,
                &method,
            )
            .await?;
            Ok::<_, anyhow::Error>(source)
        }
        .await;
        let worker = match startup {
            Ok(worker) => worker,
            Err(error) => {
                let _ = source::cleanup(&self.deployment).await;
                return Err(Failure::new(
                    "transport_unavailable",
                    format!("ARP 验证预检或启动失败：{error:#}"),
                ));
            }
        };
        let run_id = Uuid::new_v4().to_string();
        let cancel = Arc::new(Notify::new());
        let record = VerificationRun {
            id: run_id.clone(),
            method: method.clone(),
            path: PATH.into(),
            status: "running".into(),
            started_at: now(),
            finished_at: None,
            source_container_id: worker.container_id.clone(),
            applied_config: config.clone(),
            report: None,
            error: None,
            cleanup_complete: false,
            cancel: cancel.clone(),
        };
        {
            let mut state = self.state.lock().await;
            state.verification = Some(record);
        }
        let ret_id = run_id.clone();
        tokio::spawn(async move {
            let _gate = gate;
            let outcome = tokio::select! {
                result = source::run_verification_peer(
                    &self.deployment,
                    &session_id,
                    &run_id,
                    &method,
                    &config,
                    &worker,
                ) => result,
                _ = cancel.notified() => Err(anyhow::anyhow!("ARP 内置验证已取消")),
            };
            let cleanup = source::cleanup(&self.deployment).await;
            let mut state = self.state.lock().await;
            if let Some(current) = state.verification.as_mut().filter(|v| v.id == run_id) {
                current.finished_at = Some(now());
                match outcome {
                    Ok(report) => {
                        current.status = if report["passed"] == true {
                            "passed"
                        } else {
                            "failed"
                        }
                        .into();
                        current.report = Some(report);
                    }
                    Err(error) => {
                        current.status = "error".into();
                        current.error = Some(format!("{error:#}"));
                    }
                }
                match cleanup {
                    Ok(()) => current.cleanup_complete = true,
                    Err(error) => {
                        current.status = "error".into();
                        current.error = Some(format!(
                            "{}; temporary container cleanup failed: {error:#}",
                            current.error.as_deref().unwrap_or("test completed")
                        ));
                    }
                }
            }
        });
        Ok(ret_id)
    }

    pub async fn cancel_verification(&self) -> bool {
        let state = self.state.lock().await;
        let Some(run) = state
            .verification
            .as_ref()
            .filter(|run| run.status == "running")
        else {
            return false;
        };
        run.cancel.notify_one();
        true
    }
}

async fn execute_round(worker: &Source, number: u16, timeout_ms: u32) -> Round {
    let mut round = match worker.round("send", number).await {
        Ok(round) => round,
        Err(error) => match worker.round("get", number).await {
            Ok(round) if round.status != RoundStatus::Unknown => round,
            _ => return Round::failed(number, None, format!("发帧回执不可用：{error:#}")),
        },
    };
    let deadline =
        tokio::time::Instant::now() + Duration::from_millis(u64::from(timeout_ms) + 2_000);
    while round.status == RoundStatus::Pending {
        let checked = tokio::time::timeout_at(deadline, async {
            tokio::time::sleep(Duration::from_millis(40)).await;
            worker.round("get", number).await
        })
        .await;
        match checked {
            Ok(Ok(result)) if result.status != RoundStatus::Unknown => round = result,
            Ok(Ok(_)) => return Round::failed(number, round.sent, "ARP 本轮结果不可用。".into()),
            Ok(Err(error)) => {
                return Round::failed(number, round.sent, format!("等待 ARP 应答失败：{error:#}"));
            }
            Err(_) => return Round::failed(number, round.sent, "读取 ARP 结果超时。".into()),
        }
    }
    round
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[tokio::test]
    async fn saved_form_persists_with_0600_mode_and_reloads() {
        let dir = std::env::temp_dir().join(format!("plab-arp-client-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join(form_file());
        let form = Form {
            timeout_ms: 777,
            count: 3,
            ..Form::default()
        };
        assert!(save_form(&file, form.clone(), std::fs::File::sync_all).unwrap());
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let ws = Workspace::for_deployment(
            &dir,
            Uuid::new_v4().to_string(),
            super::super::MODULE.image().unwrap().1.into(),
        );
        let snap = ws.snapshot("sess").await;
        assert_eq!(snap["storage_error"], false);
        assert_eq!(snap["last_form"]["timeout_ms"], 777);
        assert_eq!(snap["last_form"]["count"], 3);
        assert_eq!(ws.protocol_status(), "ready");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn busy_gate_reports_checking_without_blocking_snapshot() {
        let dir = std::env::temp_dir().join(format!("plab-arp-client-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let ws = Workspace::for_deployment(
            &dir,
            Uuid::new_v4().to_string(),
            super::super::MODULE.image().unwrap().1.into(),
        );
        let _guard = ws.acquire().unwrap();
        assert!(ws.busy());
        assert_eq!(ws.protocol_status(), "checking");
        let snap = ws.snapshot("sess").await;
        assert_eq!(snap["busy"], true);
        let err = ws.submit(Form::default()).await.unwrap_err();
        assert_eq!(err.code, "busy");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
