use super::{
    MODULE, form_file, read_form,
    request::{Attempt, AttemptError, Form, InputError, limits},
    save_form,
};
use crate::limits::MAX_SUBMISSION_BYTES;
use serde::Serialize;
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
    exception_code: Option<u8>,
    exception_name: Option<String>,
    elapsed_ms: u64,
    values: Vec<Value>,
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
            exception_code: attempt.exception_code,
            exception_name: attempt.exception_name.clone(),
            elapsed_ms: attempt.elapsed_ms,
            values: attempt.values.clone(),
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
    input: tokio::process::ChildStdin,
    output: tokio::io::BufReader<tokio::process::ChildStdout>,
    _process: tokio::process::Child,
}

const REQUEST_PURPOSE: &str = "io.protocol-target-lab.purpose=modbus-tcp-client-request";

pub(crate) async fn clear_workers(deployment: &str) -> anyhow::Result<()> {
    let owner = format!("{}={deployment}", crate::docker::OWNER);
    let ids = crate::docker::cmd(&[
        "ps",
        "--all",
        "--quiet",
        "--no-trunc",
        "--filter",
        &format!("label={owner}"),
        "--filter",
        &format!("label={REQUEST_PURPOSE}"),
    ])
    .await?;
    for id in ids.split_whitespace() {
        let raw = crate::docker::cmd(&["inspect", id]).await?;
        let containers: Vec<Value> = serde_json::from_str(&raw)?;
        let [container] = containers.as_slice() else {
            anyhow::bail!("invalid Modbus TCP Client worker inspection");
        };
        let labels = &container["Config"]["Labels"];
        anyhow::ensure!(
            container["Id"].as_str() == Some(id)
                && labels[crate::docker::OWNER].as_str() == Some(deployment)
                && labels[crate::docker::ROLE] == MODULE.entry.role_id
                && labels["io.protocol-target-lab.managed"] != "true"
                && labels["io.protocol-target-lab.test"] != "true"
                && labels[crate::docker::INSTANCE].is_null()
                && labels["io.protocol-target-lab.purpose"].as_str()
                    == Some("modbus-tcp-client-request"),
            "refusing to recover a Modbus TCP Client worker with ambiguous ownership"
        );
    }
    for id in ids.split_whitespace() {
        crate::docker::cmd(&["rm", "-f", id]).await?;
    }
    Ok(())
}

impl ContainerExecutor {
    async fn start(image: &str, deployment: &str, form: &Form) -> anyhow::Result<Self> {
        use anyhow::Context;
        use std::process::Stdio;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let prefix = &deployment[..deployment.len().min(8)];
        let container_name = format!("plab-mc-{prefix}-{}", Uuid::new_v4().simple());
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
                REQUEST_PURPOSE,
                "--label",
                &format!("{}={}", crate::docker::ROLE, MODULE.entry.role_id),
                "--pull=never",
            ])
            .args(["-i", image, "/opt/protocol-target-lab/tcp_client.py"])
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
                anyhow::bail!("Modbus TCP Client worker startup timed out")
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
    fn new_local(folder: &Path) -> Arc<Self> {
        let mut ws = Self::for_deployment(
            folder,
            Uuid::new_v4().to_string(),
            MODULE.image().unwrap().1.into(),
        );
        Arc::get_mut(&mut ws).unwrap().local_executor = true;
        ws
    }

    async fn executor(&self, form: &Form) -> Result<Executor, Failure> {
        let unavailable = || {
            Failure::new(
                "transport_unavailable",
                "Modbus TCP Client 执行镜像或容器环境不可用。",
            )
        };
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
        clear_workers(&self.deployment)
            .await
            .map_err(|_| unavailable())?;
        let image = crate::docker::prepare_image(&self.image, MODULE.entry.role_id)
            .await
            .map_err(|_| unavailable())?;
        let executor = ContainerExecutor::start(&image, &self.deployment, form)
            .await
            .map_err(|_| unavailable())?;
        Ok(Executor::Container(Box::new(executor)))
    }

    pub async fn snapshot(&self, session: &str) -> Value {
        let state = self.state.lock().await;
        json!({
            "session_id": session,
            "limits": limits(),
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
            .map_err(|_| Failure::new("submission_failed", "无法受理 Modbus TCP Client 请求。"))?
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
            return Err(Failure::new(
                "busy",
                "Modbus TCP Client 已有正在执行的任务。",
            ));
        }
        form.validate()?;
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
                            exception_code: None,
                            exception_name: None,
                            elapsed_ms: 2,
                            values: vec![json!(100), json!(200)],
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
                            exception_code: None,
                            exception_name: None,
                            elapsed_ms: 0,
                            values: Vec::new(),
                            error: Some(AttemptError {
                                kind: "executor".into(),
                                message: "Modbus TCP Client 容器中断，无法确认本次请求结果。"
                                    .into(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn persists_last_form_and_tracks_finite_batch_and_stop() {
        let dir = std::env::temp_dir().join(format!("plab-modbus-client-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let ws = Workspace::new_local(&dir);

        let form = Form {
            port: 15020,
            count: 3,
            interval_ms: 0,
            ..Form::default()
        };
        assert!(!ws.submit(form.clone()).await.unwrap());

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

        let reloaded = Workspace::new_local(&dir);
        let snap = reloaded.snapshot("s2").await;
        assert_eq!(snap["last_form"]["port"], 15020);
        assert_eq!(snap["last_form"]["count"], 3);

        // Stop during interval
        let slow = Form {
            count: 5,
            interval_ms: 500,
            ..Form::default()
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
        // Both normal completion and explicit stop must close their executor cleanly.
        assert_eq!(ws.local_closed.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(
            ws.local_force_removed
                .load(std::sync::atomic::Ordering::SeqCst),
            0
        );

        // Executor interruption must force_remove the container.
        ws.local_fail_attempt
            .store(true, std::sync::atomic::Ordering::SeqCst);
        ws.submit(Form::default()).await.unwrap();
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
