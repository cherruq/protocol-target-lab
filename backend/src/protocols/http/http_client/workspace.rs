use super::*;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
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
    status_code: Option<u16>,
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
        self.received += u16::from(attempt.status_code.is_some());
        self.failed += u16::from(attempt.error.is_some());
        self.in_flight = false;
        self.attempts.push(Summary {
            number: self.started,
            status_code: attempt.status_code,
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
    file: PathBuf,
    deployment: String,
    image: String,
    #[cfg(test)]
    local_executor: bool,
    admission: Mutex<()>,
    state: Mutex<State>,
}

enum Executor {
    Container(ContainerExecutor),
    #[cfg(test)]
    Local {
        client: Client,
        request: Request,
    },
}

impl Executor {
    async fn force_remove(self) {
        match self {
            Self::Container(container) => container.force_remove().await,
            #[cfg(test)]
            Self::Local { .. } => {}
        }
    }
}

struct ContainerExecutor {
    container_name: String,
    _process: tokio::process::Child,
    input: tokio::process::ChildStdin,
    output: tokio::io::BufReader<tokio::process::ChildStdout>,
}

const REQUEST_PURPOSE: &str = "io.protocol-target-lab.purpose=http-client-request";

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
            anyhow::bail!("invalid HTTP Client worker inspection");
        };
        let labels = &container["Config"]["Labels"];
        anyhow::ensure!(
            container["Id"].as_str() == Some(id)
                && labels[crate::docker::OWNER].as_str() == Some(deployment)
                && labels[crate::docker::ROLE] == MODULE.entry.role_id
                && labels["io.protocol-target-lab.managed"] != "true"
                && labels["io.protocol-target-lab.test"] != "true"
                && labels[crate::docker::INSTANCE].is_null()
                && labels["io.protocol-target-lab.purpose"].as_str() == Some("http-client-request"),
            "refusing to recover a worker with ambiguous ownership"
        );
    }
    // Docker IDs are immutable. Check the entire set before removing any worker.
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
        let container_name = format!("plab-hc-{prefix}-{}", Uuid::new_v4().simple());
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
            ])
            .args([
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
            .args(["-i", image])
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
                _process: process,
                input,
                output,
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
                anyhow::bail!("HTTP Client worker startup timed out")
            }
        }
    }

    async fn force_remove(self) {
        let name = self.container_name;
        drop(self.input);
        drop(self.output);
        drop(self._process);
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
            // A deployment with inconsistent ownership cannot expose saved input.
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
            admission: Mutex::new(()),
            state: Mutex::new(State {
                last_form: loaded.ok().flatten(),
                storage_error,
                current: None,
            }),
        })
    }

    #[cfg(test)]
    fn new(folder: &Path) -> Arc<Self> {
        let mut workspace = Self::for_deployment(
            folder,
            Uuid::new_v4().to_string(),
            MODULE.image().unwrap().1.into(),
        );
        Arc::get_mut(&mut workspace).unwrap().local_executor = true;
        workspace
    }

    async fn executor(&self, form: &Form, request: Request) -> Result<Executor, Failure> {
        let unavailable = || {
            Failure::new(
                "transport_unavailable",
                "HTTP Client 执行镜像或容器环境不可用。",
            )
        };
        #[cfg(test)]
        if self.local_executor {
            return Ok(Executor::Local {
                client: transport().map_err(|_| unavailable())?,
                request,
            });
        }
        drop(request);
        clear_workers(&self.deployment)
            .await
            .map_err(|_| unavailable())?;
        let image = crate::docker::prepare_image(&self.image, MODULE.entry.role_id)
            .await
            .map_err(|_| unavailable())?;
        let executor = ContainerExecutor::start(&image, &self.deployment, form)
            .await
            .map_err(|_| unavailable())?;
        Ok(Executor::Container(executor))
    }
    pub async fn snapshot(&self, session: &str) -> Value {
        let state = self.state.lock().await;
        json!({"session_id":session, "limits":limits(), "last_form":state.last_form,
            "storage_error":state.storage_error, "current":state.current})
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
        // Once the transaction starts, losing the management connection cannot drop it halfway.
        tokio::spawn(async move { workspace.commit(form, save).await })
            .await
            .map_err(|_| Failure::new("submission_failed", "无法受理 HTTP Client 请求。"))?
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
            return Err(Failure::new("busy", "HTTP Client 已有正在执行的任务。"));
        }
        let request = form.validate()?;
        let executor = self.executor(&form, request).await?;
        let remembered = form.remembered();
        let stored = remembered.clone();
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
        state.last_form = Some(remembered);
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
                    return;
                };
                if run.status == Status::Stopping {
                    run.status = Status::Stopped;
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
                Executor::Local { client, request } => Ok(execute(client, request, &form).await),
            };
            let changed = {
                let mut state = self.state.lock().await;
                let Some(run) = state.current.as_mut().filter(|r| r.generation == id) else {
                    return;
                };
                match attempt {
                    Ok(attempt) => run.record(attempt),
                    Err(_) => {
                        run.record(Attempt {
                            status_code: None,
                            elapsed_ms: 0,
                            headers: Vec::new(),
                            headers_truncated: false,
                            body: String::new(),
                            body_encoding: "text".into(),
                            body_truncated: false,
                            error: Some(AttemptError {
                                kind: "executor".into(),
                                message: "HTTP Client 容器中断，无法确认本次请求结果。".into(),
                            }),
                        });
                        run.status = Status::Completed;
                        drop(state);
                        executor.force_remove().await;
                        return;
                    }
                }
                if run.status == Status::Stopping {
                    run.status = Status::Stopped;
                    return;
                }
                if run.started == run.count {
                    run.status = Status::Completed;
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
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::time::Instant;
    use tokio::{net::TcpListener, sync::Semaphore};

    struct Fixture {
        path: PathBuf,
        heard: Arc<AtomicUsize>,
        release: Arc<Semaphore>,
        address: String,
        target: tokio::task::JoinHandle<()>,
    }

    impl Fixture {
        async fn new(held_request: usize) -> Self {
            let path = std::env::temp_dir().join(format!("plab-http-client-{}", Uuid::new_v4()));
            std::fs::create_dir(&path).unwrap();
            let heard = Arc::new(AtomicUsize::new(0));
            let release = Arc::new(Semaphore::new(0));
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = format!("http://{}", listener.local_addr().unwrap());
            let app = axum::Router::new().fallback(axum::routing::any({
                let heard = heard.clone();
                let release = release.clone();
                move || {
                    let heard = heard.clone();
                    let release = release.clone();
                    async move {
                        if heard.fetch_add(1, Ordering::SeqCst) + 1 == held_request {
                            release.acquire().await.unwrap().forget();
                        }
                        "observed"
                    }
                }
            }));
            let target = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            Self {
                path,
                heard,
                release,
                address,
                target,
            }
        }

        fn form(&self, count: u16, interval: u32) -> Form {
            let mut form = super::super::tests::form(self.address.clone());
            form.count = count;
            form.interval_ms = interval;
            form
        }

        async fn until(&self, count: usize) {
            tokio::time::timeout(Duration::from_secs(2), async {
                while self.heard.load(Ordering::SeqCst) < count {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            })
            .await
            .unwrap();
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            self.target.abort();
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    async fn current(workspace: &Workspace) -> Run {
        workspace.state.lock().await.current.clone().unwrap()
    }

    async fn terminal(workspace: &Workspace) -> Run {
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let result = current(workspace).await;
                if !result.status.active() {
                    return result;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn persistence_before_and_after_rename_has_distinct_outcomes() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = Fixture::new(0).await;
        let workspace = Workspace::new(&fixture.path);
        let mut first = fixture.form(1, 0);
        first.headers.push(Header {
            name: "aUtHoRiZaTiOn".into(),
            value: "ephemeral".into(),
        });
        assert!(!workspace.submit(first).await.unwrap());
        terminal(&workspace).await;
        let path = fixture.path.join(form_file());
        let original = std::fs::read(&path).unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(!String::from_utf8_lossy(&original).contains("ephemeral"));
        let failed = workspace
            .submit_with(fixture.form(1, 0), |_, _| {
                Err(std::io::Error::other("before rename"))
            })
            .await
            .unwrap_err();
        assert_eq!(failed.code, "save_failed");
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert_eq!(fixture.heard.load(Ordering::SeqCst), 1);
        let mut uncertain = fixture.form(1, 0);
        uncertain.body = "updated".into();
        let accepted = workspace
            .submit_with(uncertain, |p, f| {
                save_form(p, f, |_| Err(std::io::Error::other("directory sync")))
            })
            .await
            .unwrap();
        assert!(accepted);
        terminal(&workspace).await;
        assert_eq!(fixture.heard.load(Ordering::SeqCst), 2);
        let current = workspace.snapshot("current").await;
        assert_eq!(current["current"]["durability_unconfirmed"], true);
        assert_eq!(current["last_form"]["body"], "updated");
        assert_eq!(
            Workspace::new(&fixture.path).snapshot("new").await["last_form"]["body"],
            "updated"
        );
    }

    #[tokio::test]
    async fn admission_does_not_block_reads_or_queue_another_submission() {
        let fixture = Fixture::new(1).await;
        let workspace = Workspace::new(&fixture.path);
        let _pending = workspace.admission.lock().await;
        assert_eq!(workspace.protocol_status(), "checking");
        let state = tokio::time::timeout(Duration::from_millis(500), workspace.snapshot("test"))
            .await
            .unwrap();
        assert!(state["current"].is_null());
        assert_eq!(
            workspace.submit(fixture.form(1, 0)).await.unwrap_err().code,
            "busy"
        );
        assert_eq!(fixture.heard.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn protocol_status_does_not_wait_for_workspace_lock() {
        let fixture = Fixture::new(1).await;
        let workspace = Workspace::new(&fixture.path);
        let lock = workspace.state.lock().await;
        assert_eq!(workspace.protocol_status(), "checking");
        drop(lock);
        assert_eq!(workspace.protocol_status(), "ready");
    }

    #[tokio::test]
    async fn stops_in_flight_and_does_not_send_the_next_round() {
        let fixture = Fixture::new(2).await;
        let workspace = Workspace::new(&fixture.path);
        assert_eq!(workspace.protocol_status(), "ready");
        workspace.submit(fixture.form(4, 30)).await.unwrap();
        fixture.until(2).await;
        assert_eq!(workspace.protocol_status(), "sending");
        assert_eq!(
            workspace.submit(fixture.form(1, 0)).await.unwrap_err().code,
            "busy"
        );
        assert!(workspace.stop_current().await);
        let stopping = current(&workspace).await;
        assert_eq!(stopping.status, Status::Stopping);
        assert_eq!(workspace.protocol_status(), "stopping");
        assert_eq!(stopping.attempts.len(), 1);
        fixture.release.add_permits(1);
        let stopped = terminal(&workspace).await;
        assert_eq!(stopped.status, Status::Stopped);
        assert_eq!(workspace.protocol_status(), "ready");
        assert_eq!(stopped.attempts.len(), 2);
        assert_eq!(fixture.heard.load(Ordering::SeqCst), 2);
        assert!(!workspace.stop_current().await);
    }

    #[tokio::test]
    async fn timeout_is_recorded_before_the_interval_and_the_next_request() {
        let fixture = Fixture::new(1).await;
        let workspace = Workspace::new(&fixture.path);
        let mut form = fixture.form(5, 120);
        form.timeout_ms = 180;
        let start = Instant::now();
        workspace.submit(form).await.unwrap();
        fixture.until(1).await;
        assert!(start.elapsed() < Duration::from_millis(250));
        fixture.until(2).await;
        assert!(start.elapsed() >= Duration::from_millis(275));
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if current(&workspace).await.attempts.len() >= 2 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        assert!(workspace.stop_current().await);
        assert!(!current(&workspace).await.in_flight);
        let run = terminal(&workspace).await;
        assert_eq!(run.attempts.len(), 2);
        assert_eq!(run.attempts[0].error.as_ref().unwrap().kind, "timeout");
        assert_eq!(fixture.heard.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn new_send_replaces_the_previous_task_result_without_an_id_receipt() {
        let fixture = Fixture::new(0).await;
        let workspace = Workspace::new(&fixture.path);
        workspace.submit(fixture.form(1, 0)).await.unwrap();
        assert_eq!(terminal(&workspace).await.attempts.len(), 1);
        workspace.submit(fixture.form(2, 0)).await.unwrap();
        assert_eq!(terminal(&workspace).await.attempts.len(), 2);
        let snapshot = workspace.snapshot("current").await;
        let result = &snapshot["current"];
        assert_eq!(result["count"], 2);
        assert!(result.get("run_id").is_none() && result.get("request_id").is_none());
        assert_eq!(fixture.heard.load(Ordering::SeqCst), 3);
    }
}
