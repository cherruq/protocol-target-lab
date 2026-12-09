use super::*;
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::Arc,
};
use tokio::sync::{Mutex, Notify};
use uuid::Uuid;

const RECEIPT_LIMIT: usize = 256;

#[derive(Debug)]
pub struct Failure {
    status: StatusCode,
    code: &'static str,
    message: &'static str,
    field: Option<&'static str>,
    session: Option<String>,
}

impl Failure {
    fn new(status: StatusCode, code: &'static str, message: &'static str) -> Self {
        Self {
            status,
            code,
            message,
            field: None,
            session: None,
        }
    }

    pub fn malformed(status: StatusCode) -> Self {
        if status == StatusCode::PAYLOAD_TOO_LARGE {
            Self::new(status, "submission_too_large", "请求 JSON 不能超过 2 MiB。")
        } else {
            Self::new(
                status,
                "invalid_submission",
                "HTTP Client 请求参数格式无效。",
            )
        }
    }

    fn missing(code: &'static str, message: &'static str, session: &str) -> Self {
        let mut error = Self::new(StatusCode::NOT_FOUND, code, message);
        error.session = Some(session.into());
        error
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(json!({
                "session_id": self.session,
                "error": {"code": self.code, "message": self.message, "field": self.field}
            })),
        )
            .into_response()
    }
}

impl From<InputError> for Failure {
    fn from(input: InputError) -> Self {
        let mut error = Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_field",
            input.message,
        );
        error.field = Some(input.field);
        error
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Submission {
    pub request_id: Uuid,
    pub session_id: String,
    pub form: Form,
}

#[derive(Clone, Debug, Serialize)]
pub struct Receipt {
    pub request_id: Uuid,
    pub run_id: Uuid,
    pub session_id: String,
    pub durability_unconfirmed: bool,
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
    #[serde(flatten)]
    receipt: Receipt,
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
    fn new(receipt: Receipt, count: u16) -> Self {
        Self {
            receipt,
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
    receipts: VecDeque<Receipt>,
}

pub struct Workspace {
    file: PathBuf,
    client: Result<Client, reqwest::Error>,
    state: Mutex<State>,
}

type Save = fn(&Path, Form) -> std::io::Result<bool>;

impl Workspace {
    pub fn new(folder: &Path) -> Arc<Self> {
        let file = folder.join(FORM_FILE);
        let loaded = read_form(&file);
        let storage_error = loaded.is_err();
        Arc::new(Self {
            file,
            client: transport(),
            state: Mutex::new(State {
                last_form: loaded.ok().flatten(),
                storage_error,
                current: None,
                receipts: VecDeque::new(),
            }),
        })
    }

    pub async fn snapshot(&self, session: &str) -> Value {
        let state = self.state.lock().await;
        json!({"session_id":session, "limits":limits(), "last_form":state.last_form,
            "storage_error":state.storage_error, "current":state.current})
    }

    pub fn protocol_status(&self) -> &'static str {
        // Request submission can hold the lock while persisting its form.
        let Ok(state) = self.state.try_lock() else {
            return "checking";
        };
        match state.current.as_ref().map(|run| run.status) {
            Some(Status::Running) => "sending",
            Some(Status::Stopping) => "stopping",
            _ => "ready",
        }
    }

    pub async fn submit(
        self: &Arc<Self>,
        session: &str,
        submission: Submission,
    ) -> Result<Receipt, Failure> {
        self.submit_with(session, submission, |path, form| {
            save_form(path, form, std::fs::File::sync_all)
        })
        .await
    }

    async fn submit_with(
        self: &Arc<Self>,
        session: &str,
        submission: Submission,
        save: Save,
    ) -> Result<Receipt, Failure> {
        let workspace = self.clone();
        let session = session.to_owned();
        // Once the transaction starts, losing the management connection cannot drop it halfway.
        tokio::spawn(async move { workspace.commit(&session, submission, save).await })
            .await
            .map_err(|_| {
                Failure::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "submission_failed",
                    "无法受理 HTTP Client 请求。",
                )
            })?
    }

    async fn commit(
        self: Arc<Self>,
        session: &str,
        submission: Submission,
        save: Save,
    ) -> Result<Receipt, Failure> {
        if submission.session_id != session {
            let mut error = Failure::new(
                StatusCode::CONFLICT,
                "session_changed",
                "管理端会话已改变，请刷新状态。",
            );
            error.session = Some(session.into());
            return Err(error);
        }
        let mut state = self.state.lock().await;
        if let Some(receipt) = state
            .receipts
            .iter()
            .find(|r| r.request_id == submission.request_id)
        {
            return Ok(receipt.clone());
        }
        if state
            .current
            .as_ref()
            .is_some_and(|run| run.status.active())
        {
            return Err(Failure::new(
                StatusCode::CONFLICT,
                "busy",
                "HTTP Client 已有正在执行的任务。",
            ));
        }
        let request = submission.form.validate()?;
        let client = self
            .client
            .as_ref()
            .map_err(|_| {
                Failure::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "transport_unavailable",
                    "HTTP 客户端无法初始化。",
                )
            })?
            .clone();
        let remembered = submission.form.remembered();
        let stored = remembered.clone();
        let file = self.file.clone();
        let save_error = || {
            Failure::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "save_failed",
                "保存最近请求参数失败，任务未受理。",
            )
        };
        let durable = tokio::task::spawn_blocking(move || save(&file, stored))
            .await
            .map_err(|_| save_error())?
            .map_err(|_| save_error())?;
        let receipt = Receipt {
            request_id: submission.request_id,
            run_id: Uuid::new_v4(),
            session_id: session.into(),
            durability_unconfirmed: !durable,
        };
        state.last_form = Some(remembered);
        state.storage_error = false;
        state.current = Some(Run::new(receipt.clone(), submission.form.count));
        state.receipts.push_back(receipt.clone());
        if state.receipts.len() > RECEIPT_LIMIT {
            state.receipts.pop_front();
        }
        drop(state);
        let run_id = receipt.run_id;
        tokio::spawn(async move { self.run(run_id, client, request, submission.form).await });
        Ok(receipt)
    }

    async fn run(&self, id: Uuid, client: Client, request: Request, form: Form) {
        loop {
            {
                let mut state = self.state.lock().await;
                let Some(run) = state.current.as_mut().filter(|r| r.receipt.run_id == id) else {
                    return;
                };
                if run.status == Status::Stopping {
                    run.status = Status::Stopped;
                    return;
                }
                run.started += 1;
                run.in_flight = true;
            }
            let attempt = execute(&client, &request, &form).await;
            let changed = {
                let mut state = self.state.lock().await;
                let Some(run) = state.current.as_mut().filter(|r| r.receipt.run_id == id) else {
                    return;
                };
                run.record(attempt);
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

    pub async fn get_run(&self, id: Uuid, session: &str) -> Result<Run, Failure> {
        let state = self.state.lock().await;
        state
            .current
            .as_ref()
            .filter(|run| run.receipt.run_id == id)
            .cloned()
            .ok_or_else(|| {
                Failure::missing("run_unavailable", "运行详情已被替换或不再可用。", session)
            })
    }

    pub async fn stop(&self, id: Uuid, session: &str) -> Result<Run, Failure> {
        let mut state = self.state.lock().await;
        let run = state
            .current
            .as_mut()
            .filter(|run| run.receipt.run_id == id)
            .ok_or_else(|| {
                Failure::missing(
                    "run_unavailable",
                    "要停止的运行已被替换或不再可用。",
                    session,
                )
            })?;
        if run.status == Status::Running {
            run.status = Status::Stopping;
            run.changed.notify_one();
        }
        Ok(run.clone())
    }

    pub async fn receipt(&self, id: Uuid, session: &str) -> Result<Value, Failure> {
        let state = self.state.lock().await;
        let receipt = state
            .receipts
            .iter()
            .find(|r| r.request_id == id)
            .ok_or_else(|| {
                Failure::missing(
                    "submission_unknown",
                    "找不到原提交回执，受理结果不确定。",
                    session,
                )
            })?;
        let mut value = serde_json::to_value(receipt).expect("serializable receipt");
        value["run_available"] = json!(
            state
                .current
                .as_ref()
                .is_some_and(|r| r.receipt.run_id == receipt.run_id)
        );
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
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

        fn submission(&self, count: u16, interval: u32) -> Submission {
            let mut form = super::super::tests::form(self.address.clone());
            form.count = count;
            form.interval_ms = interval;
            Submission {
                request_id: Uuid::new_v4(),
                session_id: "current".into(),
                form,
            }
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

    async fn terminal(workspace: &Workspace, receipt: &Receipt) -> Run {
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let result = workspace.get_run(receipt.run_id, "current").await.unwrap();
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
        let mut first = fixture.submission(1, 0);
        first.form.headers.push(Header {
            name: "aUtHoRiZaTiOn".into(),
            value: "ephemeral".into(),
        });
        let first = workspace.submit("current", first).await.unwrap();
        terminal(&workspace, &first).await;
        let path = fixture.path.join(FORM_FILE);
        let original = std::fs::read(&path).unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(!String::from_utf8_lossy(&original).contains("ephemeral"));
        let failed = workspace
            .submit_with("current", fixture.submission(1, 0), |_, _| {
                Err(std::io::Error::other("before rename"))
            })
            .await
            .unwrap_err();
        assert_eq!(failed.code, "save_failed");
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert_eq!(fixture.heard.load(Ordering::SeqCst), 1);
        let mut uncertain = fixture.submission(1, 0);
        uncertain.form.body = "updated".into();
        let id = uncertain.request_id;
        let accepted = workspace
            .submit_with("current", uncertain, |p, f| {
                save_form(p, f, |_| Err(std::io::Error::other("directory sync")))
            })
            .await
            .unwrap();
        assert!(accepted.durability_unconfirmed);
        terminal(&workspace, &accepted).await;
        assert_eq!(fixture.heard.load(Ordering::SeqCst), 2);
        let recovered = workspace.receipt(id, "current").await.unwrap();
        assert_eq!(recovered["run_id"], json!(accepted.run_id));
        assert_eq!(recovered["durability_unconfirmed"], true);
        assert_eq!(
            Workspace::new(&fixture.path).snapshot("new").await["last_form"]["body"],
            "updated"
        );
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
        let accepted = workspace
            .submit("current", fixture.submission(4, 30))
            .await
            .unwrap();
        fixture.until(2).await;
        assert_eq!(workspace.protocol_status(), "sending");
        assert_eq!(
            workspace
                .submit("current", fixture.submission(1, 0))
                .await
                .unwrap_err()
                .code,
            "busy"
        );
        let stopping = workspace.stop(accepted.run_id, "current").await.unwrap();
        assert_eq!(stopping.status, Status::Stopping);
        assert_eq!(workspace.protocol_status(), "stopping");
        assert_eq!(stopping.attempts.len(), 1);
        fixture.release.add_permits(1);
        let stopped = terminal(&workspace, &accepted).await;
        assert_eq!(stopped.status, Status::Stopped);
        assert_eq!(workspace.protocol_status(), "ready");
        assert_eq!(stopped.attempts.len(), 2);
        assert_eq!(fixture.heard.load(Ordering::SeqCst), 2);
        assert_eq!(
            workspace
                .stop(accepted.run_id, "current")
                .await
                .unwrap()
                .status,
            Status::Stopped
        );
    }

    #[tokio::test]
    async fn timeout_is_recorded_before_the_interval_and_the_next_request() {
        let fixture = Fixture::new(1).await;
        let workspace = Workspace::new(&fixture.path);
        let mut submission = fixture.submission(5, 120);
        submission.form.timeout_ms = 180;
        let start = Instant::now();
        let accepted = workspace.submit("current", submission).await.unwrap();
        fixture.until(1).await;
        assert!(start.elapsed() < Duration::from_millis(250));
        fixture.until(2).await;
        assert!(start.elapsed() >= Duration::from_millis(275));
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if workspace
                    .get_run(accepted.run_id, "current")
                    .await
                    .unwrap()
                    .attempts
                    .len()
                    >= 2
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        let stopped = workspace.stop(accepted.run_id, "current").await.unwrap();
        assert!(!stopped.in_flight);
        let run = terminal(&workspace, &accepted).await;
        assert_eq!(run.attempts.len(), 2);
        assert_eq!(run.attempts[0].error.as_ref().unwrap().kind, "timeout");
        assert_eq!(fixture.heard.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn retained_receipts_survive_result_replacement_and_reject_wrong_sessions() {
        let fixture = Fixture::new(0).await;
        let workspace = Workspace::new(&fixture.path);
        let first = workspace
            .submit("current", fixture.submission(1, 0))
            .await
            .unwrap();
        terminal(&workspace, &first).await;
        let mut duplicate = fixture.submission(1, 0);
        duplicate.request_id = first.request_id;
        assert_eq!(
            workspace.submit("current", duplicate).await.unwrap().run_id,
            first.run_id
        );
        assert_eq!(fixture.heard.load(Ordering::SeqCst), 1);
        let mut stale = fixture.submission(1, 0);
        stale.session_id = "old".into();
        assert_eq!(
            workspace.submit("current", stale).await.unwrap_err().code,
            "session_changed"
        );
        let second = workspace
            .submit("current", fixture.submission(1, 0))
            .await
            .unwrap();
        terminal(&workspace, &second).await;
        assert!(workspace.get_run(first.run_id, "current").await.is_err());
        let receipt = workspace
            .receipt(first.request_id, "current")
            .await
            .unwrap();
        assert_eq!(receipt["run_id"], json!(first.run_id));
        assert_eq!(receipt["run_available"], false);
        {
            let mut state = workspace.state.lock().await;
            for _ in state.receipts.len()..RECEIPT_LIMIT {
                state.receipts.push_back(Receipt {
                    request_id: Uuid::new_v4(),
                    ..first.clone()
                });
            }
        }
        let third = workspace
            .submit("current", fixture.submission(1, 0))
            .await
            .unwrap();
        terminal(&workspace, &third).await;
        assert_eq!(
            workspace
                .receipt(first.request_id, "current")
                .await
                .unwrap_err()
                .code,
            "submission_unknown"
        );
        assert_eq!(fixture.heard.load(Ordering::SeqCst), 3);
    }
}
