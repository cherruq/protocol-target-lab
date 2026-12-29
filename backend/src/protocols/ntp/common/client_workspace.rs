use super::client_request::{Attempt, AttemptError, Form, InputError, NtpClientSpec, limits};
use crate::{
    api::ApiError,
    framework::registry::Entry,
    limits::MAX_SUBMISSION_BYTES,
    manager::{Data, Shared},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::sync::{Mutex, Notify};
use uuid::Uuid;

#[derive(Debug)]
pub struct Failure {
    pub(crate) code: &'static str,
    pub(crate) message: &'static str,
}

impl Failure {
    fn new(code: &'static str, message: &'static str) -> Self {
        Self { code, message }
    }
}

impl From<InputError> for Failure {
    fn from(input: InputError) -> Self {
        Self::new("invalid_field", input.message)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SavedForm {
    version: u8,
    form: Form,
}

fn read_form(path: &Path, spec: &NtpClientSpec) -> std::io::Result<Option<Form>> {
    use std::io::{Error, ErrorKind, Read};
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take((MAX_SUBMISSION_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_SUBMISSION_BYTES {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "saved client form exceeded size limit",
        ));
    }
    let saved: SavedForm = serde_json::from_slice(&bytes).map_err(Error::other)?;
    if saved.version != 1 || saved.form.validate(spec).is_err() {
        return Err(Error::new(ErrorKind::InvalidData, "invalid saved form"));
    }
    Ok(Some(saved.form))
}

fn save_form(
    path: &Path,
    form: Form,
    sync_directory: impl FnOnce(&std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<bool> {
    crate::storage::write_private_json(path, &SavedForm { version: 1, form }, sync_directory)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Running,
    Stopping,
    Stopped,
    Completed,
}

impl Status {
    fn active(self) -> bool {
        matches!(self, Self::Running | Self::Stopping)
    }
}

#[derive(Clone, Serialize)]
struct Summary {
    number: u16,
    responded: bool,
    version: Option<u8>,
    mode: Option<u8>,
    stratum: Option<u8>,
    leap: Option<u8>,
    ref_id: Option<String>,
    offset_ms: Option<f64>,
    delay_ms: Option<f64>,
    root_delay_ms: Option<f64>,
    root_dispersion_ms: Option<f64>,
    tx_timestamp: Option<String>,
    elapsed_ms: u64,
    error: Option<AttemptError>,
}

#[derive(Clone, Serialize)]
pub struct Run {
    #[serde(skip)]
    generation: Uuid,
    durability_unconfirmed: bool,
    status: Status,
    count: u16,
    started: u16,
    received: u16,
    failed: u16,
    in_flight: bool,
    attempts: Vec<Summary>,
    last: Option<Attempt>,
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
            received: 0,
            failed: 0,
            in_flight: false,
            attempts: Vec::new(),
            last: None,
            changed: Arc::new(Notify::new()),
        }
    }

    fn record(&mut self, attempt: Attempt) {
        self.received += u16::from(attempt.responded);
        self.failed += u16::from(attempt.error.is_some());
        self.in_flight = false;
        self.attempts.push(Summary {
            number: self.started,
            responded: attempt.responded,
            version: attempt.version,
            mode: attempt.mode,
            stratum: attempt.stratum,
            leap: attempt.leap,
            ref_id: attempt.ref_id.clone(),
            offset_ms: attempt.offset_ms,
            delay_ms: attempt.delay_ms,
            root_delay_ms: attempt.root_delay_ms,
            root_dispersion_ms: attempt.root_dispersion_ms,
            tx_timestamp: attempt.tx_timestamp.clone(),
            elapsed_ms: attempt.elapsed_ms,
            error: attempt.error.clone(),
        });
        self.last = Some(attempt);
    }
}

struct State {
    last_form: Option<Form>,
    storage_error: bool,
    current: Option<Run>,
}

pub struct Workspace {
    spec: &'static NtpClientSpec,
    file: PathBuf,
    deployment: String,
    image: String,
    #[cfg(test)]
    local_executor: bool,
    #[cfg(test)]
    local_closed: Arc<std::sync::atomic::AtomicUsize>,
    #[cfg(test)]
    local_force_removed: Arc<std::sync::atomic::AtomicUsize>,
    #[cfg(test)]
    local_fail_attempt: std::sync::atomic::AtomicBool,
    admission: Mutex<()>,
    state: Mutex<State>,
}

enum Executor {
    Container(Box<ContainerExecutor>),
    #[cfg(test)]
    Local {
        closed: Arc<std::sync::atomic::AtomicUsize>,
        force_removed: Arc<std::sync::atomic::AtomicUsize>,
        fail_attempt: bool,
    },
}

impl Executor {
    async fn close(self) {
        match self {
            Self::Container(container) => container.close().await,
            #[cfg(test)]
            Self::Local { closed, .. } => {
                closed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
    }

    async fn force_remove(self) {
        match self {
            Self::Container(container) => container.force_remove().await,
            #[cfg(test)]
            Self::Local { force_removed, .. } => {
                force_removed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
    }
}

struct ContainerExecutor {
    container_name: String,
    // Keep stdin/stdout before _process so pipes close before the child handle drops.
    input: tokio::process::ChildStdin,
    output: tokio::io::BufReader<tokio::process::ChildStdout>,
    _process: tokio::process::Child,
}

pub async fn clear_workers(spec: &NtpClientSpec, deployment: &str) -> anyhow::Result<()> {
    let owner = format!("{}={deployment}", crate::docker::OWNER);
    let purpose = format!("io.protocol-target-lab.purpose={}", spec.purpose_value);
    let ids = crate::docker::cmd(&[
        "ps",
        "--all",
        "--quiet",
        "--no-trunc",
        "--filter",
        &format!("label={owner}"),
        "--filter",
        &format!("label={purpose}"),
    ])
    .await?;
    for id in ids.split_whitespace() {
        let raw = crate::docker::cmd(&["inspect", id]).await?;
        let containers: Vec<Value> = serde_json::from_str(&raw)?;
        let [container] = containers.as_slice() else {
            anyhow::bail!("invalid {} worker inspection", spec.display_name);
        };
        let labels = &container["Config"]["Labels"];
        anyhow::ensure!(
            container["Id"].as_str() == Some(id)
                && labels[crate::docker::OWNER].as_str() == Some(deployment)
                && labels[crate::docker::ROLE] == spec.role_id
                && labels["io.protocol-target-lab.managed"] != "true"
                && labels["io.protocol-target-lab.test"] != "true"
                && labels[crate::docker::INSTANCE].is_null()
                && labels["io.protocol-target-lab.purpose"].as_str() == Some(spec.purpose_value),
            "refusing to recover a {} worker with ambiguous ownership",
            spec.display_name
        );
    }
    for id in ids.split_whitespace() {
        crate::docker::cmd(&["rm", "-f", id]).await?;
    }
    Ok(())
}

impl ContainerExecutor {
    async fn start(
        spec: &NtpClientSpec,
        image: &str,
        deployment: &str,
        form: &Form,
    ) -> anyhow::Result<Self> {
        use anyhow::Context;
        use std::process::Stdio;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let prefix = &deployment[..deployment.len().min(8)];
        let container_name = format!(
            "{}-{prefix}-{}",
            spec.container_prefix,
            Uuid::new_v4().simple()
        );
        let purpose = format!("io.protocol-target-lab.purpose={}", spec.purpose_value);
        let socket =
            std::env::var("PLAB_DOCKER_SOCKET").unwrap_or_else(|_| "/var/run/docker.sock".into());
        let mut process = tokio::process::Command::new("docker")
            .arg("--host")
            .arg(format!("unix://{socket}"))
            .args([
                "run",
                "--rm",
                "--name",
                &container_name,
                "--network=host",
                "--read-only",
                "--cap-drop=ALL",
                "--ipc=private",
                "--user",
                "65532:65532",
                "--security-opt",
                "no-new-privileges",
                "--log-driver",
                "none",
            ])
            .args(["--label", &format!("{}={deployment}", crate::docker::OWNER)])
            .args([
                "--label",
                &purpose,
                "--label",
                &format!("{}={}", crate::docker::ROLE, spec.role_id),
                "--pull=never",
            ])
            .args([
                "-i",
                image,
                &format!("/opt/protocol-target-lab/{}", spec.worker_entry),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let mut input = process.stdin.take().context("worker stdin unavailable")?;
        let output = process.stdout.take().context("worker stdout unavailable")?;
        let mut output = tokio::io::BufReader::new(output);
        let mut request = serde_json::to_vec(form)?;
        request.push(b'\n');
        let startup = tokio::time::timeout(Duration::from_secs(10), async {
            input.write_all(&request).await?;
            let mut ready = [0; 6];
            output.read_exact(&mut ready).await?;
            anyhow::ensure!(&ready == b"ready\n", "invalid worker startup response");
            Ok::<(), anyhow::Error>(())
        })
        .await;
        match startup {
            Ok(Ok(())) => Ok(Self {
                container_name,
                input,
                output,
                _process: process,
            }),
            Ok(Err(error)) => {
                drop(input);
                let _ = process.kill().await;
                let _ = crate::docker::cmd(&["rm", "-f", &container_name]).await;
                Err(error)
            }
            Err(_) => {
                drop(input);
                let _ = process.kill().await;
                let _ = crate::docker::cmd(&["rm", "-f", &container_name]).await;
                anyhow::bail!("{} worker startup timed out", spec.display_name)
            }
        }
    }

    async fn close(mut self) {
        use tokio::io::AsyncWriteExt;

        let _ =
            tokio::time::timeout(Duration::from_millis(500), self.input.write_all(b"quit\n")).await;
        let _ = tokio::time::timeout(Duration::from_millis(500), self.input.shutdown()).await;
        drop(self.input);
        drop(self.output);
        let exited_cleanly = tokio::time::timeout(Duration::from_secs(2), self._process.wait())
            .await
            .is_ok_and(|res| res.is_ok_and(|status| status.success()));
        if !exited_cleanly {
            let _ = self._process.kill().await;
            let _ = self._process.wait().await;
            let _ = crate::docker::cmd(&["rm", "-f", &self.container_name]).await;
        }
    }

    async fn force_remove(mut self) {
        let name = self.container_name;
        drop(self.input);
        drop(self.output);
        let _ = self._process.kill().await;
        let _ = self._process.wait().await;
        let _ = crate::docker::cmd(&["rm", "-f", &name]).await;
    }

    async fn begin_attempt(&mut self) -> anyhow::Result<()> {
        use tokio::io::AsyncWriteExt;
        tokio::time::timeout(Duration::from_secs(2), self.input.write_all(b"send\n")).await??;
        Ok(())
    }

    async fn read_attempt(&mut self, timeout_ms: u32) -> anyhow::Result<Attempt> {
        use tokio::io::{AsyncBufReadExt, AsyncReadExt};

        let budget = Duration::from_millis(u64::from(timeout_ms)) + Duration::from_secs(10);
        tokio::time::timeout(budget, async {
            let mut line = Vec::new();
            (&mut self.output)
                .take((MAX_SUBMISSION_BYTES + 1) as u64)
                .read_until(b'\n', &mut line)
                .await?;
            if line.len() > MAX_SUBMISSION_BYTES || line.last() != Some(&b'\n') {
                anyhow::bail!("missing or oversized worker response");
            }
            Ok(serde_json::from_slice(&line)?)
        })
        .await?
    }
}

type Save = fn(&Path, Form) -> std::io::Result<bool>;

impl Workspace {
    pub fn for_deployment(
        spec: &'static NtpClientSpec,
        form_file: &str,
        folder: &Path,
        deployment: String,
        image: String,
    ) -> Arc<Self> {
        let file = folder.join(form_file);
        let loaded = if deployment.is_empty() {
            Ok(None)
        } else {
            read_form(&file, spec)
        };
        let storage_error = loaded.is_err();
        Arc::new(Self {
            spec,
            file,
            deployment,
            image,
            #[cfg(test)]
            local_executor: false,
            #[cfg(test)]
            local_closed: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            #[cfg(test)]
            local_force_removed: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            #[cfg(test)]
            local_fail_attempt: std::sync::atomic::AtomicBool::new(false),
            admission: Mutex::new(()),
            state: Mutex::new(State {
                last_form: loaded.ok().flatten(),
                storage_error,
                current: None,
            }),
        })
    }

    #[cfg(test)]
    fn new_local(spec: &'static NtpClientSpec, form_file: &str, folder: &Path) -> Arc<Self> {
        let mut ws = Self::for_deployment(
            spec,
            form_file,
            folder,
            Uuid::new_v4().to_string(),
            "local-test-image".into(),
        );
        Arc::get_mut(&mut ws).unwrap().local_executor = true;
        ws
    }

    async fn executor(&self, form: &Form) -> Result<Executor, Failure> {
        let unavailable =
            || Failure::new("transport_unavailable", "客户端执行镜像或容器环境不可用。");
        #[cfg(test)]
        if self.local_executor {
            return Ok(Executor::Local {
                closed: self.local_closed.clone(),
                force_removed: self.local_force_removed.clone(),
                fail_attempt: self
                    .local_fail_attempt
                    .load(std::sync::atomic::Ordering::SeqCst),
            });
        }
        clear_workers(self.spec, &self.deployment)
            .await
            .map_err(|_| unavailable())?;
        let image = crate::docker::prepare_image(&self.image, self.spec.role_id)
            .await
            .map_err(|_| unavailable())?;
        let executor = ContainerExecutor::start(self.spec, &image, &self.deployment, form)
            .await
            .map_err(|_| unavailable())?;
        Ok(Executor::Container(Box::new(executor)))
    }

    pub async fn snapshot(&self, session: &str) -> Value {
        let state = self.state.lock().await;
        json!({
            "session_id": session,
            "limits": limits(self.spec),
            "last_form": state.last_form,
            "storage_error": state.storage_error,
            "current": state.current
        })
    }

    pub fn protocol_status(&self) -> &'static str {
        if self.admission.try_lock().is_err() {
            return "checking";
        }
        let Ok(state) = self.state.try_lock() else {
            return "checking";
        };
        match state.current.as_ref().map(|run| run.status) {
            Some(Status::Running) => "sending",
            Some(Status::Stopping) => "stopping",
            _ => "ready",
        }
    }

    pub async fn submit(self: &Arc<Self>, form: Form) -> Result<bool, Failure> {
        self.submit_with(form, |path, form| {
            save_form(path, form, std::fs::File::sync_all)
        })
        .await
    }

    async fn submit_with(self: &Arc<Self>, form: Form, save: Save) -> Result<bool, Failure> {
        let workspace = self.clone();
        tokio::spawn(async move { workspace.commit(form, save).await })
            .await
            .map_err(|_| Failure::new("submission_failed", "无法受理客户端请求。"))?
    }

    async fn commit(self: Arc<Self>, form: Form, save: Save) -> Result<bool, Failure> {
        let admission = self
            .admission
            .try_lock()
            .map_err(|_| Failure::new("busy", "正在受理另一个请求。"))?;
        if self
            .state
            .lock()
            .await
            .current
            .as_ref()
            .is_some_and(|run| run.status.active())
        {
            return Err(Failure::new("busy", "当前客户端已有正在执行的任务。"));
        }
        form.validate(self.spec)?;
        let executor = self.executor(&form).await?;
        let stored = form.clone();
        let file = self.file.clone();
        let save_error = || Failure::new("save_failed", "保存最近请求参数失败，任务未受理。");
        let saved = tokio::task::spawn_blocking(move || save(&file, stored)).await;
        let durable = match saved {
            Ok(Ok(durable)) => durable,
            _ => {
                executor.force_remove().await;
                return Err(save_error());
            }
        };
        let generation = Uuid::new_v4();
        let mut state = self.state.lock().await;
        state.last_form = Some(form.clone());
        state.storage_error = false;
        state.current = Some(Run::new(generation, !durable, form.count));
        drop(state);
        drop(admission);
        tokio::spawn(async move { self.run(generation, executor, form).await });
        Ok(!durable)
    }

    async fn run(&self, id: Uuid, mut executor: Executor, form: Form) {
        loop {
            let dispatched = {
                let mut state = self.state.lock().await;
                let Some(run) = state.current.as_mut().filter(|r| r.generation == id) else {
                    drop(state);
                    executor.close().await;
                    return;
                };
                if run.status == Status::Stopping {
                    run.status = Status::Stopped;
                    drop(state);
                    executor.close().await;
                    return;
                }
                run.started += 1;
                run.in_flight = true;
                match &mut executor {
                    Executor::Container(container) => container.begin_attempt().await,
                    #[cfg(test)]
                    Executor::Local { .. } => Ok(()),
                }
            };
            let attempt = match &mut executor {
                Executor::Container(container) => match dispatched {
                    Ok(()) => container.read_attempt(form.timeout_ms).await,
                    Err(error) => Err(error),
                },
                #[cfg(test)]
                Executor::Local { fail_attempt, .. } => {
                    if *fail_attempt {
                        Err(anyhow::anyhow!("simulated worker interruption"))
                    } else {
                        Ok(Attempt {
                            responded: true,
                            version: Some(form.version),
                            mode: Some(4),
                            stratum: Some(2),
                            leap: Some(0),
                            ref_id: Some("127.127.1.1".into()),
                            offset_ms: Some(0.012),
                            delay_ms: Some(0.085),
                            root_delay_ms: Some(0.0),
                            root_dispersion_ms: Some(0.004),
                            tx_timestamp: Some("2026-12-29T03:00:00.000000Z".into()),
                            elapsed_ms: 1,
                            error: None,
                        })
                    }
                }
            };
            let changed = {
                let mut state = self.state.lock().await;
                let Some(run) = state.current.as_mut().filter(|r| r.generation == id) else {
                    drop(state);
                    executor.close().await;
                    return;
                };
                match attempt {
                    Ok(attempt) => run.record(attempt),
                    Err(_) => {
                        run.record(Attempt {
                            responded: false,
                            version: None,
                            mode: None,
                            stratum: None,
                            leap: None,
                            ref_id: None,
                            offset_ms: None,
                            delay_ms: None,
                            root_delay_ms: None,
                            root_dispersion_ms: None,
                            tx_timestamp: None,
                            elapsed_ms: 0,
                            error: Some(AttemptError {
                                kind: "executor".into(),
                                message: format!(
                                    "{} 容器中断，无法确认本次请求结果。",
                                    self.spec.display_name
                                ),
                            }),
                        });
                        run.status = if run.status == Status::Stopping {
                            Status::Stopped
                        } else {
                            Status::Completed
                        };
                        drop(state);
                        executor.force_remove().await;
                        return;
                    }
                }
                if run.status == Status::Stopping {
                    run.status = Status::Stopped;
                    drop(state);
                    executor.close().await;
                    return;
                }
                if run.started == run.count {
                    run.status = Status::Completed;
                    drop(state);
                    executor.close().await;
                    return;
                }
                run.changed.clone()
            };
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(form.interval_ms.into())) => {},
                _ = changed.notified() => {},
            }
        }
    }

    pub async fn stop_current(&self) -> bool {
        let mut state = self.state.lock().await;
        let Some(run) = state.current.as_mut().filter(|run| run.status.active()) else {
            return false;
        };
        run.status = Status::Stopping;
        run.changed.notify_one();
        true
    }
}

pub fn details(ws: &Arc<Workspace>, data: &Data, image_error: Option<&str>) -> Value {
    let error = data
        .config_error
        .as_deref()
        .or(data.docker_error.as_deref())
        .or(image_error);
    let status = ws.protocol_status();
    json!({
        "status": if status == "ready" && error.is_some() {
            "environment-unavailable"
        } else {
            status
        },
        "available": error.is_none(),
        "error": error
    })
}

pub async fn invoke(
    spec: &'static NtpClientSpec,
    ws: Arc<Workspace>,
    manager: Shared,
    entry: Entry,
    operation: String,
    input: Value,
) -> Value {
    if operation == "send" {
        if crate::manager::Manager::writable(&*manager.data.lock().await).is_err() {
            return json!({"kind":"rejected","data":{
                "code":"configuration_unavailable","message":"当前部署配置不可用。"
            }});
        }
        let form: Form = match serde_json::from_value(input) {
            Ok(form) => form,
            Err(_) => {
                return json!({"kind":"rejected","data":{
                    "code":"invalid_input","field":"input","message":"请求字段缺失或格式错误。"
                }});
            }
        };
        if let Err(error) = form.validate(spec) {
            return json!({"kind":"rejected","data":{
                "code":"invalid_input","field":error.field,"message":error.message
            }});
        }
        return match ws.submit(form).await {
            Ok(durability_unconfirmed) => json!({"kind":"accepted","data":{
                "task_type":"send","durability_unconfirmed":durability_unconfirmed
            }}),
            Err(error) => json!({"kind":"rejected","data":{
                "code":error.code,"message":error.message
            }}),
        };
    }
    if operation == "stop" && input.is_null() {
        return if ws.stop_current().await {
            json!({"kind":"result","data":{"task_type":"send","stopping":true}})
        } else {
            json!({"kind":"rejected","data":{
                "code":"idle","message":format!("没有正在执行的 {} 请求。", spec.display_name)
            }})
        };
    }
    if operation != "status" || !input.is_null() {
        return json!({"kind":"rejected","data":{
            "message":"unsupported operation or invalid input"
        }});
    }
    let image_errors = manager.cached_image_errors().await;
    let mut data = ws.snapshot(&manager.session_id).await;
    data["role_id"] = json!(entry.role_id);
    let d = manager.data.lock().await;
    let info = details(&ws, &d, image_errors.get(entry.role_id).map(String::as_str));
    data["status"] = info["status"].clone();
    data["error"] = info["error"].clone();
    json!({"kind":"result","data":data})
}

pub async fn describe(
    spec: &'static NtpClientSpec,
    ws: Arc<Workspace>,
    manager: Shared,
    entry: Entry,
) -> Result<Value, ApiError> {
    let id = entry.role_id.to_owned();
    let state = ws.snapshot(&manager.session_id).await;
    Ok(json!({
        "schema_version": 1,
        "manager_version": env!("CARGO_PKG_VERSION"),
        "language": "zh-CN",
        "role_id": entry.role_id,
        "protocol": entry.protocol,
        "role": entry.role,
        "name": entry.name,
        "sections": crate::descriptions::sections(entry.role_id),
        "workspace": null,
        "configuration": {"saved": state["last_form"], "applied": null},
        "request_state": state,
        "commands": {
            "describe": ["plabctl", "describe", id],
            "invoke": ["plabctl", "invoke", id, "--input", "request.json"]
        },
        "requests": {
            "status": {"operation": "status", "input": null},
            "stop": {"operation": "stop", "input": null},
            "send": {"operation": "send", "input": Form::default_for(spec)}
        },
        "notes": [
            format!(
                "一次提交使用一个独立无特权只读容器（ntplib 0.4.0，{}）；停止仅作用于当前发送任务。",
                spec.rfc_label
            )
        ]
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_CLIENT: NtpClientSpec = NtpClientSpec {
        role_id: "sample_query_client",
        display_name: "Sample NTP Client",
        rfc_label: "RFC 5905 NTPv4",
        purpose_value: "sample-query-request",
        container_prefix: "plab-nc",
        worker_entry: "run_ntp_query.py",
        allowed_versions: &[2, 3, 4],
        default_version: 4,
        default_port: 123,
    };

    #[tokio::test]
    async fn persists_last_form_and_closes_executor_on_every_exit_path() {
        let dir = std::env::temp_dir().join(format!("plab-ntp-client-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let ws = Workspace::new_local(&SAMPLE_CLIENT, "sample_client.json", &dir);

        let form = Form {
            port: 11230,
            count: 3,
            interval_ms: 0,
            ..Form::default_for(&SAMPLE_CLIENT)
        };
        assert!(!ws.submit(form).await.unwrap());

        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let snap = ws.snapshot("s1").await;
                if snap["current"]["status"] == "completed" {
                    assert_eq!(snap["current"]["attempts"].as_array().unwrap().len(), 3);
                    assert_eq!(snap["current"]["received"], 3);
                    assert_eq!(snap["current"]["failed"], 0);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();

        let reloaded = Workspace::new_local(&SAMPLE_CLIENT, "sample_client.json", &dir);
        let snap = reloaded.snapshot("s2").await;
        assert_eq!(snap["last_form"]["port"], 11230);
        assert_eq!(snap["last_form"]["count"], 3);

        // Explicit stop during interval must close cleanly
        let slow = Form {
            count: 5,
            interval_ms: 500,
            ..Form::default_for(&SAMPLE_CLIENT)
        };
        ws.submit(slow).await.unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(ws.stop_current().await);
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let s = ws.snapshot("s1").await;
                if s["current"]["status"] == "stopped" {
                    assert!(s["current"]["attempts"].as_array().unwrap().len() < 5);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(ws.local_closed.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(
            ws.local_force_removed
                .load(std::sync::atomic::Ordering::SeqCst),
            0
        );

        // Executor interruption must force_remove
        ws.local_fail_attempt
            .store(true, std::sync::atomic::Ordering::SeqCst);
        ws.submit(Form::default_for(&SAMPLE_CLIENT)).await.unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let s = ws.snapshot("s1").await;
                if s["current"]["status"] == "completed" && s["current"]["failed"] == 1 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            ws.local_force_removed
                .load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
