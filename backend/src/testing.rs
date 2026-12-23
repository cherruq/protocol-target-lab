use crate::{docker, framework::Failure, manager::Shared, model::ProtocolConfig};
use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    process::Stdio,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{io::AsyncReadExt, process::Command};

const TEST: &str = "io.protocol-target-lab.test";
const RUN: &str = "io.protocol-target-lab.test-run";
const SESSION: &str = "io.protocol-target-lab.session";
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Serialize)]
pub struct TestRun {
    pub id: String,
    pub instance_id: String,
    #[serde(flatten)]
    pub request: Value,
    pub status: String,
    pub started_at: u64,
    pub finished_at: Option<u64>,
    pub container_name: String,
    pub source_container_id: String,
    pub applied_config: ProtocolConfig,
    pub report: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<Value>,
    pub error: Option<String>,
    pub cleanup_complete: bool,
}

pub fn replace_network_arg(args: &mut [String], network: String) -> Result<()> {
    let position = args
        .iter()
        .position(|arg| arg == "--network")
        .context("missing --network argument")?;
    let target = args
        .get_mut(position + 1)
        .context("missing --network value")?;
    *target = network;
    Ok(())
}

async fn test_containers(deployment: &str) -> Result<Vec<Value>> {
    let ids = docker::cmd(&[
        "ps",
        "-aq",
        "--no-trunc",
        "--filter",
        &format!("label={}={deployment}", docker::OWNER),
        "--filter",
        &format!("label={TEST}=true"),
    ])
    .await?;
    if ids.trim().is_empty() {
        return Ok(vec![]);
    }
    let mut result = vec![];
    for id in ids.split_whitespace() {
        match docker::cmd(&["inspect", id]).await {
            Ok(text) => result.extend(serde_json::from_str::<Vec<Value>>(&text)?),
            Err(error) if error.to_string().contains("No such") => {}
            Err(error) => return Err(error),
        }
    }
    Ok(result)
}

async fn remove_test(value: &Value, deployment: &str, run_id: &str) -> Result<()> {
    let container = docker::container_id(value)?;
    let current = match docker::cmd(&["inspect", &container]).await {
        Ok(text) => serde_json::from_str::<Vec<Value>>(&text)?,
        Err(error) if error.to_string().contains("No such") => return Ok(()),
        Err(error) => return Err(error),
    };
    let [actual] = current.as_slice() else {
        bail!("ambiguous test identity")
    };
    let labels = &actual["Config"]["Labels"];
    let expected = &value["Config"]["Labels"];
    if docker::container_id(actual)? != container
        || labels != expected
        || labels[docker::PURPOSE] != "verification"
        || labels[SESSION]
            .as_str()
            .and_then(|s| uuid::Uuid::parse_str(s).ok())
            .is_none()
        || labels[docker::ROLE]
            .as_str()
            .and_then(crate::protocols::published_module)
            .and_then(|m| m.service)
            .is_none()
    {
        bail!("unverified test identity")
    }
    if labels[docker::OWNER].as_str() != Some(deployment)
        || labels[TEST].as_str() != Some("true")
        || labels[RUN].as_str() != Some(run_id)
        || labels["io.protocol-target-lab.managed"].as_str() == Some("true")
    {
        bail!("refusing cleanup of a container with mismatched test ownership");
    }
    match docker::cmd(&["rm", "--force", &container]).await {
        Ok(_) => Ok(()),
        Err(error) if error.to_string().contains("No such") => Ok(()),
        Err(error) => Err(error),
    }
}

pub async fn cleanup_tests(
    deployment: &str,
    keep_session: Option<&str>,
    instances: &[crate::model::Instance],
) -> Result<Vec<Value>> {
    let mut cleaned = vec![];
    for value in test_containers(deployment).await? {
        let labels = &value["Config"]["Labels"];
        if !instances
            .iter()
            .any(|i| labels[docker::INSTANCE] == i.id && labels[docker::ROLE] == i.role_id)
        {
            continue;
        }
        if keep_session
            .is_some_and(|session| value["Config"]["Labels"][SESSION].as_str() == Some(session))
        {
            continue;
        }
        let run = value["Config"]["Labels"][RUN]
            .as_str()
            .context("test container has no run identity; refusing cleanup")?;
        uuid::Uuid::parse_str(run).context("invalid test run identity")?;
        remove_test(&value, deployment, run).await?;
        cleaned.push(value);
    }
    Ok(cleaned)
}

pub async fn reap_stale(manager: &Shared, deployment: &str) -> Result<()> {
    let instances = manager.data.lock().await.doc.instances.clone();
    let cleaned = cleanup_tests(deployment, Some(&manager.session_id), &instances).await?;
    if !cleaned.is_empty() {
        let mut data = manager.data.lock().await;
        crate::manager::Manager::event(
            &mut data,
            format!(
                "cleaned {} interrupted one-shot client containers",
                cleaned.len()
            ),
        );
    }
    let pending = {
        let data = manager.data.lock().await;
        data.tests
            .values()
            .filter(|test| test.status != "running" && !test.cleanup_complete)
            .map(|test| {
                (
                    test.instance_id.clone(),
                    test.id.clone(),
                    test.applied_config.role_id(),
                )
            })
            .collect::<Vec<_>>()
    };
    for (instance, id, role) in pending {
        cleanup_run(deployment, &instance, &id, role).await?;
        let mut data = manager.data.lock().await;
        if let Some(test) = data.tests.get_mut(&instance).filter(|test| test.id == id) {
            test.cleanup_complete = true;
        }
    }
    Ok(())
}

pub async fn begin(manager: &Shared, instance_id: &str, request: Value) -> Result<()> {
    if !request.is_object() {
        return Err(Failure::invalid_input(
            "verification request must be a JSON object",
        ));
    }
    let control = manager.control(instance_id).await?;
    let (deployment, instance) = {
        let data = manager.data.lock().await;
        crate::manager::Manager::writable(&data)?;
        if data
            .tests
            .get(instance_id)
            .is_some_and(|test| test.status == "running")
        {
            return Err(Failure::busy());
        }
        let instance = data
            .doc
            .instances
            .iter()
            .find(|instance| instance.id == instance_id)
            .ok_or_else(|| Failure::not_found("instance not found"))?
            .clone();
        if !instance.enabled || instance.status != "running" || instance.current_operation.is_some()
        {
            return Err(Failure::conflict(
                "instance must be running and idle before client testing",
            ));
        }
        (data.doc.deployment_id.clone(), instance)
    };
    let config = instance
        .applied_config
        .clone()
        .ok_or_else(|| Failure::conflict("instance has no applied configuration"))?;
    crate::protocols::verification::validate_request(&config, &request)?;
    let resources =
        docker::active_service_resources(&deployment, instance_id, &instance.role_id).await?;
    if resources.len() != 1
        || !docker::running(&resources[0])
        || !docker::matches(&resources[0], &config)
    {
        return Err(Failure::conflict(
            "no unique running target matches the applied configuration",
        ));
    }
    let source_id = docker::container_id(&resources[0])?;
    let image_id = docker::prepare_image(
        manager.settings.image_for(config.role_id()),
        config.role_id(),
    )
    .await
    .map_err(|_| {
        Failure::conflict("client image is unavailable; import the matching protocol image")
    })?;
    let metadata: Vec<Value> =
        serde_json::from_str(&docker::cmd(&["image", "inspect", &image_id]).await?)?;
    let [metadata] = metadata.as_slice() else {
        bail!("expected exactly one client image")
    };
    crate::protocols::verification::preflight_request(
        &config,
        &manager.settings,
        &request,
        metadata,
        &resources[0],
        &image_id,
        &deployment,
    )
    .await?;
    cleanup_tests(&deployment, None, &[instance])
        .await
        .context("cannot clean previous client resources")?;
    spawn_test(
        manager,
        deployment,
        image_id,
        TestRun::new(instance_id, request, config, source_id),
        control,
    )
    .await;
    Ok(())
}

impl TestRun {
    fn new(instance_id: &str, request: Value, config: ProtocolConfig, source_id: String) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            instance_id: instance_id.into(),
            request,
            status: "running".into(),
            started_at: now(),
            finished_at: None,
            container_name: String::new(),
            source_container_id: source_id,
            applied_config: config,
            report: None,
            progress: None,
            error: None,
            cleanup_complete: false,
        }
    }
}

async fn spawn_test(
    manager: &Shared,
    deployment: String,
    image_id: String,
    mut run: TestRun,
    control: std::fs::File,
) {
    run.container_name = format!("plab-test-{}-{}", &deployment[..8], run.id);
    {
        let mut data = manager.data.lock().await;
        if data.tests.len() >= 64
            && !data.tests.contains_key(&run.instance_id)
            && let Some(old) = data
                .tests
                .iter()
                .min_by_key(|(_, test)| test.started_at)
                .map(|(id, _)| id.clone())
        {
            data.tests.remove(&old);
        }
        data.tests.insert(run.instance_id.clone(), run.clone());
    }
    let manager = manager.clone();
    tokio::spawn(async move {
        let _control = control;
        let cleanup_secs =
            crate::protocols::verification::cleanup_timeout_secs(&run.applied_config);
        let outcome = run_client(&manager, &deployment, &image_id, &run).await;
        let cleanup = tokio::time::timeout(
            Duration::from_secs(cleanup_secs),
            cleanup_run(
                &deployment,
                &run.instance_id,
                &run.id,
                run.applied_config.role_id(),
            ),
        )
        .await
        .unwrap_or_else(|_| {
            Err(anyhow::anyhow!(
                "temporary container cleanup exceeded {cleanup_secs}-second reserve"
            ))
        });
        let mut data = manager.data.lock().await;
        if let Some(current) = data
            .tests
            .get_mut(&run.instance_id)
            .filter(|test| test.id == run.id)
        {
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
        let label = run
            .request
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("verification");
        crate::manager::Manager::event(
            &mut data,
            format!("{}: client {label} test completed", run.instance_id),
        );
    });
}

async fn cleanup_run(deployment: &str, instance: &str, run_id: &str, role: &str) -> Result<()> {
    for value in test_containers(deployment).await? {
        if value["Config"]["Labels"][RUN].as_str() == Some(run_id)
            && value["Config"]["Labels"][docker::INSTANCE] == instance
        {
            if value["Config"]["Labels"][docker::ROLE] != role {
                bail!("verification container role mismatch");
            }
            remove_test(&value, deployment, run_id).await?;
        }
    }
    Ok(())
}

async fn run_client(
    manager: &Shared,
    deployment: &str,
    image: &str,
    run: &TestRun,
) -> Result<Value> {
    let mut args = vec![
        "run".into(),
        "--rm".into(),
        "--name".into(),
        run.container_name.clone(),
        "--network".into(),
        "host".into(),
        "--restart".into(),
        "no".into(),
        "--pull".into(),
        "never".into(),
        "--log-driver".into(),
        "json-file".into(),
        "--log-opt".into(),
        "max-size=1m".into(),
        "--log-opt".into(),
        "max-file=1".into(),
        "--label".into(),
        format!("{}={deployment}", docker::OWNER),
        "--label".into(),
        format!("{}={}", docker::INSTANCE, run.instance_id),
        "--label".into(),
        format!("{TEST}=true"),
        "--label".into(),
        format!("{}=verification", docker::PURPOSE),
        "--label".into(),
        format!("{}={}", docker::ROLE, run.applied_config.role_id()),
        "--label".into(),
        format!("{RUN}={}", run.id),
        "--label".into(),
        format!("{SESSION}={}", manager.session_id),
    ];
    let verification = crate::protocols::verification::Verification::prepare(
        run,
        &manager.settings,
        deployment,
        image,
        &mut args,
    )
    .await?;
    let (report_limit, limit) = verification.limits();
    let stderr_limit = verification.stderr_limit();
    let strict_stderr = verification.strict_stderr();
    let mut child = Command::new("docker")
        .arg("--host")
        .arg(format!(
            "unix://{}",
            std::env::var("PLAB_DOCKER_SOCKET").unwrap_or_else(|_| "/var/run/docker.sock".into())
        ))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let mut stdout = child
        .stdout
        .take()
        .context("client stdout unavailable")?
        .take(report_limit + 1);
    let stderr = child.stderr.take().context("client stderr unavailable")?;
    let mut out = vec![];
    let run_result = tokio::time::timeout(Duration::from_secs(limit), async {
        let mut previous: Option<Value> = None;
        let wait_fut = child.wait();
        let out_fut = stdout.read_to_end(&mut out);
        let err_fut = read_stderr_stream(
            stderr,
            stderr_limit,
            strict_stderr,
            |line| {
                let parsed = verification.parse_progress_line(run, line, previous.as_ref())?;
                if let Some(progress) = &parsed {
                    previous = Some(progress.clone());
                }
                Ok(parsed)
            },
            |progress| {
                let manager = manager.clone();
                let instance_id = run.instance_id.clone();
                let run_id = run.id.clone();
                async move {
                    let mut data = manager.data.lock().await;
                    if let Some(current) = data
                        .tests
                        .get_mut(&instance_id)
                        .filter(|test| test.id == run_id && test.status == "running")
                    {
                        current.progress = Some(progress);
                    }
                }
            },
        );
        tokio::pin!(wait_fut);
        tokio::pin!(out_fut);
        tokio::pin!(err_fut);
        let mut status_res = None;
        let mut out_done = false;
        let mut err_res = None;
        while status_res.is_none() || !out_done || err_res.is_none() {
            tokio::select! {
                res = &mut wait_fut, if status_res.is_none() => {
                    status_res = Some(res?);
                }
                res = &mut out_fut, if !out_done => {
                    res?;
                    out_done = true;
                }
                res = &mut err_fut, if err_res.is_none() => {
                    err_res = Some(res?);
                }
            }
        }
        Result::<_>::Ok((
            status_res.context("client exit status missing")?,
            err_res.context("client stderr missing")?,
        ))
    })
    .await;
    let (status, err) = match run_result {
        Ok(Ok(pair)) => pair,
        Ok(Err(error)) => {
            let _ = child.kill().await;
            return Err(error);
        }
        Err(_) => {
            let _ = child.kill().await;
            bail!("client execution exceeded the {limit}-second limit");
        }
    };
    if out.len() as u64 > report_limit {
        bail!(
            "client report exceeded the {} KiB limit",
            report_limit / 1024
        );
    }
    let mut report: Value = serde_json::from_slice(&out).with_context(|| {
        format!(
            "client did not return a valid JSON report (exit {}): {}",
            status.code().unwrap_or(-1),
            String::from_utf8_lossy(&err)
                .chars()
                .take(2000)
                .collect::<String>()
        )
    })?;
    if !report["passed"].is_boolean() || !report["checks"].is_array() {
        bail!("invalid client report contract");
    }
    if !status.success() && report["passed"] == true {
        report["passed"] = false.into();
        report["error"] = "client returned a failure exit status".into();
    }
    report["exit_code"] = json!(status.code());
    report["scope"] = "same-host disposable client; does not prove cross-node reachability".into();
    let target = docker::owned(deployment, Some(&run.instance_id)).await?;
    if !verification_target_matches(&target, &run.source_container_id, &run.applied_config)? {
        report["passed"] = false.into();
        report["error"] = "target container changed or stopped during testing".into();
    }
    verification
        .confirm(run, &manager.settings, deployment, &target, &mut report)
        .await;
    Ok(report)
}

async fn read_stderr_stream<R, P, O, Fut>(
    mut stderr: R,
    stderr_limit: usize,
    strict_stderr: bool,
    mut parse_line: P,
    mut on_progress: O,
) -> Result<Vec<u8>>
where
    R: tokio::io::AsyncRead + Unpin,
    P: FnMut(&[u8]) -> Result<Option<Value>>,
    O: FnMut(Value) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let mut total = 0usize;
    let mut pending = Vec::new();
    let mut diagnostics = Vec::new();
    let mut discarding = false;
    let mut chunk = [0u8; 2048];
    loop {
        let n = stderr.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n);
        if discarding {
            continue;
        }
        if total > stderr_limit {
            if strict_stderr {
                bail!("client stderr exceeded {stderr_limit}-byte limit");
            }
            let room = 2000usize.saturating_sub(diagnostics.len());
            diagnostics.extend_from_slice(&chunk[..n.min(room)]);
            pending.clear();
            discarding = true;
            continue;
        }
        for &byte in &chunk[..n] {
            if byte == b'\n' {
                if let Some(progress) = parse_line(&pending)? {
                    on_progress(progress).await;
                } else if diagnostics.len() < 2000 {
                    let take = pending.len().min(2000 - diagnostics.len());
                    diagnostics.extend_from_slice(&pending[..take]);
                    if diagnostics.len() < 2000 {
                        diagnostics.push(b'\n');
                    }
                }
                pending.clear();
            } else {
                pending.push(byte);
                if pending.len() > 4096 {
                    if strict_stderr {
                        bail!("client stderr line exceeded 4096 bytes");
                    }
                    let room = 2000usize.saturating_sub(diagnostics.len());
                    diagnostics.extend_from_slice(&pending[..pending.len().min(room)]);
                    pending.clear();
                }
            }
        }
    }
    if !discarding && !pending.is_empty() {
        if let Some(progress) = parse_line(&pending)? {
            on_progress(progress).await;
        } else if diagnostics.len() < 2000 {
            let take = pending.len().min(2000 - diagnostics.len());
            diagnostics.extend_from_slice(&pending[..take]);
        }
    }
    Ok(diagnostics)
}

fn verification_target_matches(
    target: &[Value],
    source_container_id: &str,
    applied_config: &ProtocolConfig,
) -> Result<bool> {
    let [container] = target else {
        return Ok(false);
    };
    Ok(docker::running(container)
        && docker::container_id(container)? == source_container_id
        && docker::matches(container, applied_config))
}

pub fn empty_results() -> HashMap<String, TestRun> {
    HashMap::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verification_does_not_accept_a_replacement_with_the_same_configuration() {
        let source = crate::model::Document::new().instances.remove(0).config;
        let mut target = json!({"Id":"expected","State":{"Running":true},
            "Config":{"Labels":{(docker::HASH):source.fingerprint()}}});
        assert!(
            verification_target_matches(std::slice::from_ref(&target), "expected", &source)
                .unwrap()
        );
        target["Id"] = "replacement".into();
        assert!(!verification_target_matches(&[target], "expected", &source).unwrap());
    }

    #[tokio::test]
    async fn non_strict_stderr_drains_large_streams_without_blocking() {
        let payload = vec![b'x'; 128 * 1024];
        let diagnostics =
            read_stderr_stream(payload.as_slice(), 8192, false, |_| Ok(None), |_| async {})
                .await
                .unwrap();
        assert_eq!(diagnostics.len(), 2000);
    }

    #[tokio::test]
    async fn strict_stderr_fails_fast_on_line_limit_total_limit_or_invalid_progress() {
        let overlong = vec![b'a'; 5000];
        assert!(
            read_stderr_stream(
                overlong.as_slice(),
                262_144,
                true,
                |_| Ok(None),
                |_| async {}
            )
            .await
            .is_err()
        );
        let overflow = b"short line\n".repeat(100);
        assert!(
            read_stderr_stream(overflow.as_slice(), 256, true, |_| Ok(None), |_| async {})
                .await
                .is_err()
        );
        let bad = b"bad progress\n";
        assert!(
            read_stderr_stream(
                bad.as_slice(),
                262_144,
                true,
                |_| bail!("bad progress"),
                |_| async {}
            )
            .await
            .is_err()
        );
    }
}
