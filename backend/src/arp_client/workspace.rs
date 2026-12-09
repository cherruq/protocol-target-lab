use super::{
    ArpClientConfig,
    request::{self, Form},
    source::{self, Round, RoundStatus, Source},
};
use crate::{api::ApiError, docker, l2, manager::Shared, model::ProtocolConfig};
use anyhow::{Context, Result, bail};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::sync::{Mutex, Notify, OwnedMutexGuard};
use uuid::Uuid;

const FORM_FILE: &str = "arp-client-last-request.json";
const RECEIPTS: usize = 256;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Submission {
    pub request_id: Uuid,
    pub session_id: String,
    pub repeat: bool,
    pub form: Form,
}

#[derive(Clone, Serialize)]
pub struct Receipt {
    request_id: Uuid,
    run_id: Uuid,
    session_id: String,
    durability_unconfirmed: bool,
}

#[derive(Clone, Copy, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Running,
    Stopping,
    Stopped,
    Completed,
    Failed,
}

#[derive(Clone, Serialize)]
pub struct Run {
    #[serde(flatten)]
    receipt: Receipt,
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
    fn record(&mut self, round: Round) {
        self.sent += u16::from(round.sent == Some(true));
        self.in_flight = false;
        self.attempts.push(round);
    }
}

struct State {
    last_form: Option<Form>,
    storage_error: bool,
    current: Option<Run>,
    receipts: VecDeque<Receipt>,
}

pub struct Workspace {
    path: PathBuf,
    state: Mutex<State>,
    gate: Arc<Mutex<()>>,
}

impl Workspace {
    pub fn new(data: &Path) -> Self {
        let path = data.join(FORM_FILE);
        let loaded = read_form(&path);
        Self {
            path,
            gate: Arc::new(Mutex::new(())),
            state: Mutex::new(State {
                storage_error: loaded.is_err(),
                last_form: loaded.ok().flatten(),
                current: None,
                receipts: VecDeque::new(),
            }),
        }
    }

    pub fn busy(&self) -> bool {
        self.gate.try_lock().is_err()
    }

    pub fn protocol_status(&self) -> &'static str {
        let Ok(state) = self.state.try_lock() else {
            return "checking";
        };
        match state.current.as_ref().map(|run| run.status) {
            Some(Status::Running) => "sending",
            Some(Status::Stopping) => "stopping",
            _ => "ready",
        }
    }

    pub fn acquire(&self) -> Result<OwnedMutexGuard<()>> {
        self.gate.clone().try_lock_owned().context(
            "ARP workspace already has an active request, verification or legacy operation",
        )
    }

    pub async fn saved(&self) -> Option<Form> {
        self.state.lock().await.last_form.clone()
    }

    pub async fn snapshot(&self, manager: &Shared) -> Value {
        let (legacy, seed, environment_error) = {
            let data = manager.data.lock().await;
            let instance = data
                .doc
                .instances
                .iter()
                .find(|i| i.protocol_id == "arp-client");
            let legacy = instance.map(|i| json!({
                "id": i.id, "enabled": i.enabled, "status": i.status, "container_id": i.container_id,
                "operation": i.current_operation, "error": i.error, "runtime_error": i.runtime_error,
            }));
            let seed = instance.and_then(|i| match &i.config {
                ProtocolConfig::ArpClient(config) => Some(Form::from_legacy(config)),
                _ => None,
            });
            (legacy, seed, data.config_error.clone())
        };
        let state = self.state.lock().await;
        json!({
            "session_id": manager.session_id, "limits": {
                "max_count": request::MAX_COUNT, "max_interval_ms": request::MAX_INTERVAL_MS,
                "min_timeout_ms": request::MIN_TIMEOUT_MS, "max_timeout_ms": request::MAX_TIMEOUT_MS,
            },
            "last_form": state.last_form.as_ref().or(seed.as_ref()),
            "storage_error": state.storage_error, "environment_error": environment_error,
            "legacy": legacy, "current": state.current, "busy": self.busy(),
        })
    }

    pub async fn submit(manager: Shared, submission: Submission) -> Result<Receipt, ApiError> {
        tokio::spawn(async move { Self::commit(manager, submission).await })
            .await
            .map_err(|err| ApiError(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?
    }

    async fn commit(manager: Shared, submission: Submission) -> Result<Receipt, ApiError> {
        let workspace = &manager.arp_workspace;
        if submission.session_id != manager.session_id {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "管理端会话已更改，请刷新状态。".into(),
            ));
        }
        if let Some(receipt) = workspace.find_receipt(submission.request_id).await {
            return Ok(receipt);
        }
        let gate = match workspace.acquire() {
            Ok(gate) => gate,
            Err(error) => {
                // Admission can be in progress. A second request can use the
                // lookup endpoint after the first transaction publishes its receipt.
                return workspace
                    .find_receipt(submission.request_id)
                    .await
                    .ok_or_else(|| ApiError(StatusCode::CONFLICT, error.to_string()));
            }
        };
        if let Some(receipt) = workspace.find_receipt(submission.request_id).await {
            return Ok(receipt);
        }
        let config = submission
            .form
            .worker_config()
            .map_err(|err| ApiError(StatusCode::UNPROCESSABLE_ENTITY, format!("{err:#}")))?;
        let (deployment, _) = idle_deployment(&manager)
            .await
            .map_err(|err| ApiError(StatusCode::CONFLICT, format!("{err:#}")))?;
        let form = submission.form;
        let count = if submission.repeat { form.count } else { 1 };
        let interval = form.interval_ms;
        let path = workspace.path.clone();
        let stored = form.clone();
        let durable = tokio::task::spawn_blocking(move || save_form(&path, &stored))
            .await
            .map_err(|err| ApiError(StatusCode::INTERNAL_SERVER_ERROR, err.to_string()))?
            .map_err(|err| {
                ApiError(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("保存请求参数失败：{err:#}"),
                )
            })?;
        let receipt = Receipt {
            request_id: submission.request_id,
            run_id: Uuid::new_v4(),
            session_id: manager.session_id.clone(),
            durability_unconfirmed: !durable,
        };
        {
            let mut state = workspace.state.lock().await;
            state.last_form = Some(form);
            state.storage_error = false;
            state.current = Some(Run {
                receipt: receipt.clone(),
                status: Status::Running,
                count,
                started: 0,
                sent: 0,
                in_flight: false,
                attempts: Vec::new(),
                error: None,
                changed: Arc::new(Notify::new()),
            });
            state.receipts.push_back(receipt.clone());
            if state.receipts.len() > RECEIPTS {
                state.receipts.pop_front();
            }
        }
        tokio::spawn(async move {
            let _gate = gate;
            manager
                .arp_workspace
                .run(&manager, &deployment, config, count, interval)
                .await;
        });
        Ok(receipt)
    }

    async fn find_receipt(&self, id: Uuid) -> Option<Receipt> {
        self.state
            .lock()
            .await
            .receipts
            .iter()
            .find(|r| r.request_id == id)
            .cloned()
    }

    pub async fn receipt(&self, id: Uuid, session: &str) -> Result<Value, ApiError> {
        let state = self.state.lock().await;
        let receipt = state
            .receipts
            .iter()
            .find(|r| r.request_id == id)
            .ok_or_else(|| {
                ApiError(
                    StatusCode::NOT_FOUND,
                    format!("受理结果未知，当前会话 {session}。"),
                )
            })?;
        let mut result = serde_json::to_value(receipt).expect("serializable ARP receipt");
        result["run_available"] = json!(
            state
                .current
                .as_ref()
                .is_some_and(|r| r.receipt.run_id == receipt.run_id)
        );
        Ok(result)
    }

    pub async fn get_run(&self, id: Uuid) -> Result<Run, ApiError> {
        self.state
            .lock()
            .await
            .current
            .as_ref()
            .filter(|r| r.receipt.run_id == id)
            .cloned()
            .ok_or_else(missing_run)
    }

    pub async fn stop(&self, id: Uuid) -> Result<Run, ApiError> {
        let mut state = self.state.lock().await;
        let run = state
            .current
            .as_mut()
            .filter(|r| r.receipt.run_id == id)
            .ok_or_else(missing_run)?;
        if run.status == Status::Running {
            run.status = Status::Stopping;
            run.changed.notify_one();
        }
        Ok(run.clone())
    }

    async fn run(
        &self,
        manager: &Shared,
        deployment: &str,
        config: ArpClientConfig,
        count: u16,
        interval: u32,
    ) {
        let execution = self
            .run_rounds(manager, deployment, &config, count, interval)
            .await;
        let cleanup = source::cleanup(deployment).await;
        let mut state = self.state.lock().await;
        let run = state
            .current
            .as_mut()
            .expect("ARP gate protects active run");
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
        manager: &Shared,
        deployment: &str,
        config: &ArpClientConfig,
        count: u16,
        interval: u32,
    ) -> Result<()> {
        let worker = Source::start(&manager.settings, deployment, config, Some(count)).await?;
        for number in 1..=count {
            {
                let mut state = self.state.lock().await;
                let run = state
                    .current
                    .as_mut()
                    .expect("ARP gate protects active run");
                if run.status == Status::Stopping {
                    return Ok(());
                }
                // Claiming the round and accepting a stop share this lock.
                // A claimed round may settle even if the next operation is Stop.
                run.started = number;
                run.in_flight = true;
            }
            let round = execute_round(&worker, number, config.timeout_ms).await;
            let error = (round.status == RoundStatus::SendError)
                .then(|| round.error.clone().unwrap_or_else(|| "ARP 发帧失败".into()));
            let changed = {
                let mut state = self.state.lock().await;
                let run = state
                    .current
                    .as_mut()
                    .expect("ARP gate protects active run");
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
}

fn missing_run() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "运行详情已被替换或不可用。".into())
}

pub async fn idle_deployment(manager: &Shared) -> Result<(String, String)> {
    let (deployment, legacy) = {
        let data = manager.data.lock().await;
        crate::manager::Manager::writable(&data)?;
        let legacy = data
            .doc
            .instances
            .iter()
            .find(|i| i.protocol_id == "arp-client")
            .context("ARP Client workspace missing")?;
        if data
            .doc
            .instances
            .iter()
            .any(|i| i.id == source::task_instance(&data.doc.deployment_id))
        {
            bail!("ARP task identity conflicts with a configured instance");
        }
        (data.doc.deployment_id.clone(), legacy.clone())
    };
    if legacy.enabled || legacy.current_operation.is_some() {
        bail!("旧 ARP 实例仍在交接，请先停止旧实例。");
    }
    if !docker::owned(&deployment, Some(&legacy.id))
        .await?
        .is_empty()
        || l2::network(&deployment, &legacy.id).await?.is_some()
    {
        bail!("旧 ARP 资源尚未清理，请先停止旧实例。");
    }
    source::cleanup(&deployment)
        .await
        .context("上一次 ARP 任务资源尚未清理")?;
    Ok((deployment, legacy.id))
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

fn read_form(path: &Path) -> Result<Option<Form>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let saved: SavedForm = serde_json::from_slice(&bytes)?;
    if saved.version != 1 {
        bail!("unsupported ARP form version");
    }
    saved.form.worker_config()?;
    Ok(Some(saved.form))
}

#[derive(Deserialize, Serialize)]
struct SavedForm {
    version: u8,
    form: Form,
}

fn save_form(path: &Path, form: &Form) -> std::io::Result<bool> {
    crate::storage::write_private_json(
        path,
        &SavedForm {
            version: 1,
            form: form.clone(),
        },
        std::fs::File::sync_all,
    )
}
