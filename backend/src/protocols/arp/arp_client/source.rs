use super::{
    config::{ArpClientConfig, OBSERVER_PORT, PATH, RUNTIME_LABEL},
    link,
};
use crate::docker;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command};

pub const TASK_LABEL: &str = "io.protocol-target-lab.arp-client-task";
const CAPABILITY: &str = "io.protocol-target-lab.arp-client-finite-schema";
const WHOIS_DISCOVERY: &str = "io.protocol-target-lab.arp-client-whois-discovery-schema";
const CONTROL: &str = "/opt/protocol-target-lab/server.py";
const TEST: &str = "io.protocol-target-lab.test";
const RUN: &str = "io.protocol-target-lab.test-run";
const SESSION: &str = "io.protocol-target-lab.session";
const REPORT_LIMIT: u64 = 512 * 1024;
const VERIFICATION_TIMEOUT_SECS: u64 = 35;

pub fn task_instance(deployment: &str) -> String {
    format!("arp-task-{deployment}")
}

fn verification_peer_ps_args(
    deployment: &str,
    instance: &str,
    run_id: Option<&str>,
) -> Vec<String> {
    let mut args = vec![
        "ps".into(),
        "-aq".into(),
        "--no-trunc".into(),
        "--filter".into(),
        format!("label={}={deployment}", docker::OWNER),
        "--filter".into(),
        format!("label={}={instance}", docker::INSTANCE),
        "--filter".into(),
        format!("label={TEST}=true"),
    ];
    if let Some(run_id) = run_id {
        args.extend(["--filter".into(), format!("label={RUN}={run_id}")]);
    }
    args
}

fn verification_peer_matches(
    container: &Value,
    id: &str,
    deployment: &str,
    instance: &str,
    run_id: Option<&str>,
) -> bool {
    let labels = &container["Config"]["Labels"];
    container["Id"].as_str() == Some(id)
        && labels[docker::OWNER].as_str() == Some(deployment)
        && labels[docker::INSTANCE].as_str() == Some(instance)
        && labels[docker::ROLE] == super::MODULE.entry.role_id
        && labels[docker::PURPOSE] == "verification"
        && labels[TEST] == "true"
        && labels["io.protocol-target-lab.managed"] != "true"
        && run_id.is_none_or(|expected| labels[RUN].as_str() == Some(expected))
}

fn rm_error_is_transient(message: &str) -> bool {
    message.contains("No such") || message.contains("already in progress")
}

pub async fn cleanup_verification_peers(deployment: &str, run_id: Option<&str>) -> Result<()> {
    let instance = task_instance(deployment);
    let args = verification_peer_ps_args(deployment, &instance, run_id);
    let ids = docker::command(&args).await?;
    for id in ids.split_whitespace() {
        let raw = match docker::cmd(&["inspect", id]).await {
            Ok(raw) => raw,
            Err(error) if error.to_string().contains("No such") => continue,
            Err(error) => return Err(error),
        };
        let rows: Vec<Value> = serde_json::from_str(&raw)?;
        let [container] = rows.as_slice() else {
            bail!("ambiguous ARP verification peer inspection");
        };
        if !verification_peer_matches(container, id, deployment, &instance, run_id) {
            bail!("refusing cleanup of ARP peer with mismatched ownership");
        }
        match docker::cmd(&["rm", "--force", id]).await {
            Ok(_) => {}
            Err(error) if rm_error_is_transient(&error.to_string()) => {
                if error.to_string().contains("already in progress") {
                    for _ in 0..50 {
                        match docker::cmd(&["inspect", id]).await {
                            Err(err) if err.to_string().contains("No such") => break,
                            Ok(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                            Err(err) => return Err(err),
                        }
                    }
                }
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

pub async fn cleanup(deployment: &str) -> Result<()> {
    if deployment.is_empty() {
        return Ok(());
    }
    cleanup_verification_peers(deployment, None).await?;
    let instance = task_instance(deployment);
    let resources = docker::owned(deployment, Some(&instance)).await?;
    if resources.len() > 1 {
        bail!("multiple ARP task sources found; cleanup requires unique ownership");
    }
    if let Some(resource) = resources.first() {
        let labels = &resource["Config"]["Labels"];
        if labels[TASK_LABEL] != "1" || labels[docker::ROLE] != super::MODULE.entry.role_id {
            bail!("ARP task container ownership is ambiguous");
        }
        docker::remove(resource, deployment, &instance).await?;
    }
    link::cleanup_empty(deployment, &instance, true).await
}

pub struct Source {
    pub container_id: String,
    pub image: String,
    pub runtime: String,
    pub started_at: Value,
    pub pid: Value,
}

impl Source {
    pub async fn start(
        image_ref: &str,
        deployment: &str,
        config: &ArpClientConfig,
        count: Option<u16>,
    ) -> Result<Self> {
        let instance = task_instance(deployment);
        let image = docker::prepare_image(image_ref, super::MODULE.entry.role_id).await?;
        if count.is_none() {
            config.peer_mac()?;
        } else {
            let rows: Vec<Value> =
                serde_json::from_str(&docker::cmd(&["image", "inspect", &image]).await?)?;
            let row = rows
                .first()
                .context("ARP image inspect returned no metadata")?;
            let labels = &row["Config"]["Labels"];
            if labels[CAPABILITY] != "1" {
                bail!("ARP image does not support finite requests; import matching assets");
            }
            if config.server_mac.is_none() && labels[WHOIS_DISCOVERY] != "1" {
                bail!(
                    "ARP image does not support WHOIS without a peer MAC; import matching assets"
                );
            }
        }
        link::preflight(deployment, &instance, config, None, None).await?;
        let container_id = start_container(deployment, &instance, config, &image, count).await?;
        let mut failure = None;
        for _ in 0..15 {
            match link::snapshot(deployment, &instance, &container_id, config).await {
                Ok(snapshot) => {
                    let row = inspect(&container_id).await?;
                    let runtime = link::runtime_id(&row)?;
                    if row["Config"]["Labels"][TASK_LABEL] != "1"
                        || row["Image"] != image
                        || row["State"]["Running"] != true
                        || snapshot["runtime_id"] != runtime
                    {
                        bail!("ARP task changed during readiness verification");
                    }
                    return Ok(Self {
                        container_id,
                        image,
                        runtime,
                        started_at: row["State"]["StartedAt"].clone(),
                        pid: row["State"]["Pid"].clone(),
                    });
                }
                Err(error) => failure = Some(error),
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Err(failure.unwrap_or_else(|| anyhow::anyhow!("ARP source did not become ready")))
    }

    pub async fn round(&self, action: &str, number: u16) -> Result<Round> {
        let row = inspect(&self.container_id).await?;
        if row["Config"]["Labels"][TASK_LABEL] != "1"
            || row["Image"] != self.image
            || row["State"]["Running"] != true
            || row["State"]["StartedAt"] != self.started_at
            || row["State"]["Pid"] != self.pid
            || link::runtime_id(&row)? != self.runtime
        {
            bail!("ARP task container identity changed");
        }
        let output = docker::cmd(&[
            "exec",
            &self.container_id,
            "python3",
            CONTROL,
            "--control",
            action,
            "--round",
            &number.to_string(),
        ])
        .await?;
        let response: Round =
            serde_json::from_str(&output).context("invalid ARP worker receipt")?;
        if response.number != number || response.runtime_id != self.runtime {
            bail!("ARP worker receipt identity mismatch");
        }
        Ok(response)
    }
}

async fn start_container(
    deployment: &str,
    instance: &str,
    config: &ArpClientConfig,
    immutable_image: &str,
    count: Option<u16>,
) -> Result<String> {
    let network = link::network_for_start(deployment, instance, config).await?;
    let prefix = &deployment[..deployment.len().min(8)];
    let name = format!("plab-{prefix}-{instance}");
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let purpose = if count.is_some() {
        "arp-client-request"
    } else {
        "arp-client-verification-source"
    };
    let mut args = vec![
        "create".into(),
        "--name".into(),
        name,
        "--network".into(),
        network,
        "--restart".into(),
        "no".into(),
        "--pull".into(),
        "never".into(),
        "--log-driver".into(),
        "json-file".into(),
        "--log-opt".into(),
        "max-size=5m".into(),
        "--log-opt".into(),
        "max-file=2".into(),
        "--label".into(),
        "io.protocol-target-lab.managed=true".into(),
        "--label".into(),
        format!("{}={deployment}", docker::OWNER),
        "--label".into(),
        format!("{}={instance}", docker::INSTANCE),
        "--label".into(),
        format!("{}={}", docker::ROLE, super::MODULE.entry.role_id),
        "--label".into(),
        format!("{}={purpose}", docker::PURPOSE),
        "--label".into(),
        format!("{}={}", docker::HASH, config.fingerprint()?),
        "--label".into(),
        format!("{TASK_LABEL}=1"),
        "--label".into(),
        format!("{RUNTIME_LABEL}={nonce}"),
        "--env".into(),
        format!("PLAB_RUNTIME_ID={nonce}"),
        "--user".into(),
        "0:0".into(),
        "--cap-drop".into(),
        "ALL".into(),
        "--cap-add".into(),
        "NET_RAW".into(),
        "--ipc".into(),
        "private".into(),
    ];
    if config.link.is_bridge() {
        args.extend(["--mac-address".into(), config.source_mac.clone()]);
    }
    args.extend([
        immutable_image.to_owned(),
        "--config-json".into(),
        serde_json::to_string(config)?,
    ]);
    if let Some(count) = count {
        args.extend(["--finite-count".into(), count.to_string()]);
    }
    let container = docker::command(&args).await?.trim().to_owned();
    if let Err(error) = docker::cmd(&["start", &container]).await {
        let _ = docker::cmd(&["rm", &container]).await;
        return Err(error);
    }
    Ok(container)
}

pub async fn run_verification_peer(
    deployment: &str,
    session_id: &str,
    run_id: &str,
    method: &str,
    config: &ArpClientConfig,
    source: &Source,
) -> Result<Value> {
    let instance = task_instance(deployment);
    let before = docker::owned(deployment, Some(&instance)).await?;
    if before.len() != 1 || before[0]["Image"] != source.image {
        bail!("ARP source image changed before peer execution");
    }
    let state = link::snapshot(deployment, &instance, &source.container_id, config).await?;
    let (view, interface) =
        link::client_preflight(deployment, &instance, &source.container_id, config, method).await?;
    let boot_id = state["boot_id"]
        .as_str()
        .context("ARP boot missing")?
        .to_owned();
    let runtime_id = state["runtime_id"]
        .as_str()
        .context("ARP runtime missing")?
        .to_owned();
    let prefix = &deployment[..deployment.len().min(8)];
    let container_name = format!("plab-test-{prefix}-{run_id}");
    let mut args = vec![
        "run".into(),
        "--rm".into(),
        "--name".into(),
        container_name,
        "--network".into(),
        view.network_id.unwrap_or_else(|| "host".into()),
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
        format!("{}={instance}", docker::INSTANCE),
        "--label".into(),
        format!("{TEST}=true"),
        "--label".into(),
        format!("{}=verification", docker::PURPOSE),
        "--label".into(),
        format!("{}={}", docker::ROLE, super::MODULE.entry.role_id),
        "--label".into(),
        format!("{RUN}={run_id}"),
        "--label".into(),
        format!("{SESSION}={session_id}"),
        "--label".into(),
        format!("{}={}", link::TEST_SOURCE, source.container_id),
        "--label".into(),
        format!("{}={runtime_id}", link::PARENT_NONCE),
        "--user".into(),
        "0:0".into(),
        "--cap-drop".into(),
        "ALL".into(),
        "--cap-add".into(),
        "NET_RAW".into(),
        "--ipc".into(),
        "private".into(),
    ];
    if config.link.is_bridge() {
        args.extend(["--mac-address".into(), config.peer_mac()?.into()]);
    }
    args.extend([
        "--entrypoint".into(),
        "python3".into(),
        source.image.clone(),
        "-u".into(),
        "/opt/protocol-target-lab/client.py".into(),
        "--method".into(),
        method.to_owned(),
        "--path".into(),
        PATH.into(),
        "--config-json".into(),
        serde_json::to_string(config)?,
        "--interface".into(),
        interface,
        "--observer-host".into(),
        view.observer_host,
        "--observer-port".into(),
        OBSERVER_PORT.to_string(),
        "--expected-boot-id".into(),
        boot_id.clone(),
        "--expected-runtime-id".into(),
        runtime_id.clone(),
    ]);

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
        .take(REPORT_LIMIT + 1);
    let mut stderr = child
        .stderr
        .take()
        .context("client stderr unavailable")?
        .take(8193);
    let mut out = vec![];
    let mut err = vec![];
    let result = tokio::time::timeout(Duration::from_secs(VERIFICATION_TIMEOUT_SECS), async {
        let (status, stdout_result, stderr_result) = tokio::join!(
            child.wait(),
            stdout.read_to_end(&mut out),
            stderr.read_to_end(&mut err)
        );
        stdout_result?;
        stderr_result?;
        Result::<_>::Ok(status?)
    })
    .await;
    let status = match result {
        Ok(status) => status?,
        Err(_) => {
            let _ = child.kill().await;
            bail!("client execution exceeded the {VERIFICATION_TIMEOUT_SECS}-second limit");
        }
    };
    if out.len() as u64 > REPORT_LIMIT {
        bail!("client report exceeded the 512 KiB limit");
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
    report["scope"] =
        "same-host disposable inverse peer; does not prove physical LAN reachability".into();

    let after = docker::owned(deployment, Some(&instance)).await?;
    let source_ok = after.len() == 1
        && docker::running(&after[0])
        && docker::container_id(&after[0])? == source.container_id
        && link::container_matches(&after[0], config)
        && after[0]["State"]["Pid"] == before[0]["State"]["Pid"]
        && after[0]["State"]["StartedAt"] == before[0]["State"]["StartedAt"];
    if !source_ok {
        report["passed"] = false.into();
        report["error"] = "ARP source container changed or stopped during verification".into();
        return Ok(report);
    }
    match link::snapshot(deployment, &instance, &source.container_id, config).await {
        Ok(final_state)
            if final_state["boot_id"] == boot_id && final_state["runtime_id"] == runtime_id => {}
        Ok(_) => {
            report["passed"] = false.into();
            report["error"] = "ARP source boot/runtime identity changed during verification".into();
        }
        Err(error) => {
            report["passed"] = false.into();
            report["error"] = format!("ARP post-test source observation failed: {error:#}").into();
        }
    }
    Ok(report)
}

async fn inspect(id: &str) -> Result<Value> {
    let rows: Vec<Value> = serde_json::from_str(&docker::cmd(&["inspect", id]).await?)?;
    rows.into_iter()
        .find(|row| row["Id"] == id)
        .context("ARP task container disappeared")
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Round {
    #[serde(rename = "round")]
    pub number: u16,
    #[serde(skip_serializing)]
    runtime_id: String,
    pub status: RoundStatus,
    pub sent: Option<bool>,
    pub elapsed_ms: Option<u64>,
    pub mapping: Option<Value>,
    pub negative_silent: Option<bool>,
    pub unexpected_responses: Option<u64>,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RoundStatus {
    Unknown,
    Pending,
    Mapped,
    Timeout,
    SendError,
}

impl Round {
    pub fn failed(number: u16, sent: Option<bool>, error: String) -> Self {
        Self {
            number,
            runtime_id: String::new(),
            status: RoundStatus::SendError,
            sent,
            elapsed_ms: None,
            mapping: None,
            negative_silent: None,
            unexpected_responses: None,
            error: Some(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peer_ps_args_always_include_no_trunc_and_optional_run_filter() {
        let all = verification_peer_ps_args("dep-1", "arp-task-dep-1", None);
        assert!(all.contains(&"--no-trunc".to_owned()));
        assert!(!all.iter().any(|arg| arg.contains(RUN)));

        let scoped = verification_peer_ps_args("dep-1", "arp-task-dep-1", Some("run-42"));
        assert!(scoped.contains(&"--no-trunc".to_owned()));
        assert!(scoped.contains(&format!("label={RUN}=run-42")));
    }

    #[test]
    fn peer_ownership_requires_full_id_labels_and_matching_run_id() {
        let full_id = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let short_id = &full_id[..12];
        let deployment = "dep-1";
        let instance = task_instance(deployment);
        let base = json!({
            "Id": full_id,
            "Config": {
                "Labels": {
                    (docker::OWNER): deployment,
                    (docker::INSTANCE): instance,
                    (docker::ROLE): super::super::MODULE.entry.role_id,
                    (docker::PURPOSE): "verification",
                    (TEST): "true",
                    (RUN): "run-42"
                }
            }
        });
        assert!(verification_peer_matches(
            &base, full_id, deployment, &instance, None
        ));
        assert!(verification_peer_matches(
            &base,
            full_id,
            deployment,
            &instance,
            Some("run-42")
        ));
        assert!(!verification_peer_matches(
            &base,
            short_id,
            deployment,
            &instance,
            Some("run-42")
        ));
        assert!(!verification_peer_matches(
            &base,
            full_id,
            deployment,
            &instance,
            Some("run-other")
        ));
        for (key, value) in [
            ("io.protocol-target-lab.managed", "true"),
            (docker::PURPOSE, "service"),
            (docker::OWNER, "other-dep"),
            (docker::INSTANCE, "other-inst"),
            (TEST, "false"),
        ] {
            let mut bad = base.clone();
            bad["Config"]["Labels"][key] = json!(value);
            assert!(
                !verification_peer_matches(&bad, full_id, deployment, &instance, Some("run-42")),
                "{key}"
            );
        }
    }

    #[test]
    fn transient_rm_errors_include_no_such_and_already_in_progress() {
        assert!(rm_error_is_transient(
            "Error response from daemon: No such container: abc"
        ));
        assert!(rm_error_is_transient(
            "Error response from daemon: removal of container abc is already in progress"
        ));
        assert!(!rm_error_is_transient(
            "Error response from daemon: permission denied"
        ));
    }
}
