use super::config::{DOVECOT_VERSION, Endpoint, MailConfig, MailSpec};
use crate::docker::{command, container_id, matches, owned, running};
use crate::model::ProtocolConfig;
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashSet},
    net::{Ipv4Addr, Ipv6Addr},
    time::Duration,
};

pub const BASE_CAPS: &[&str] = &["SETUID", "SETGID", "CHOWN", "DAC_OVERRIDE"];

pub fn expected_caps(config: &MailConfig) -> BTreeSet<String> {
    let mut caps: BTreeSet<String> = BASE_CAPS.iter().map(|c| (*c).to_string()).collect();
    if config.needs_privileged_port() {
        caps.insert("NET_BIND_SERVICE".into());
    }
    caps
}

fn normalize_cap_name(cap: &str) -> String {
    cap.strip_prefix("CAP_").unwrap_or(cap).to_ascii_uppercase()
}

pub fn service_args(
    spec: &MailSpec,
    config: &MailConfig,
    immutable_image: String,
    args: &mut Vec<String>,
) -> Result<()> {
    args.extend([
        "--cap-drop".into(),
        "ALL".into(),
        "--ipc".into(),
        "private".into(),
        "--user".into(),
        "0:0".into(),
    ]);
    for cap in expected_caps(config) {
        args.extend(["--cap-add".into(), cap]);
    }
    args.extend([
        immutable_image,
        format!("/opt/protocol-target-lab/{}", spec.worker_entry),
        "--config-json".into(),
        serde_json::to_string(config)?,
    ]);
    Ok(())
}

pub fn has_required_labels(value: &Value) -> bool {
    let labels = &value["Config"]["Labels"];
    labels["io.protocol-target-lab.mail-response-schema"] == "1"
        && labels["io.protocol-target-lab.mail-client-schema"] == "1"
        && labels["io.protocol-target-lab.dovecot-version"] == DOVECOT_VERSION
        && labels["io.protocol-target-lab.tls-scenarios"] == "1"
}

pub fn matches_resource(config: &MailConfig, value: &Value) -> bool {
    let Some(cap_arr) = value["HostConfig"]["CapAdd"].as_array() else {
        return false;
    };
    let mut actual_caps = BTreeSet::new();
    for item in cap_arr {
        let Some(s) = item.as_str() else {
            return false;
        };
        if !actual_caps.insert(normalize_cap_name(s)) {
            return false;
        }
    }
    let caps_ok = actual_caps == expected_caps(config);
    value["Config"]["User"] == "0:0"
        && value["HostConfig"]["NetworkMode"] == "host"
        && value["HostConfig"]["Privileged"] == false
        && value["HostConfig"]["IpcMode"] == "private"
        && ["", "private"].contains(&value["HostConfig"]["PidMode"].as_str().unwrap_or("invalid"))
        && value["HostConfig"]["CapDrop"] == json!(["ALL"])
        && caps_ok
        && has_required_labels(value)
}

fn probe_target_valid(
    resources: &[Value],
    source_id: &str,
    expected: &ProtocolConfig,
) -> Result<bool> {
    let [container] = resources else {
        return Ok(false);
    };
    Ok(container_id(container)? == source_id && running(container) && matches(container, expected))
}

pub async fn probe(
    spec: &MailSpec,
    config: &MailConfig,
    expected: ProtocolConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    // Check container liveness and ownership first so exited workers fail fast.
    let before = owned(deployment, Some(instance)).await?;
    if !probe_target_valid(&before, source_id, &expected)? {
        bail!(
            "{} readiness target is not running or changed",
            spec.display_name
        );
    }
    // Redact configured password before passing --config-json to --health (health probe never logs in).
    let mut health_config = config.clone();
    health_config.password = "[REDACTED]".into();
    let args = vec![
        "exec".into(),
        source_id.into(),
        "python3".into(),
        "-u".into(),
        "/opt/protocol-target-lab/mail_verify.py".into(),
        "--profile".into(),
        spec.profile.into(),
        "--host".into(),
        config.probe_ip().into(),
        "--port".into(),
        config.port.to_string(),
        "--path".into(),
        spec.path.into(),
        "--config-json".into(),
        serde_json::to_string(&health_config)?,
        "--health".into(),
    ];
    let output = tokio::time::timeout(Duration::from_secs(5), command(&args))
        .await
        .with_context(|| format!("{} readiness timed out", spec.display_name))??;
    let report: Value = serde_json::from_str(output.trim())
        .with_context(|| format!("{} health output", spec.display_name))?;
    if report["passed"] != true {
        bail!(
            "{} readiness did not verify actual protocol response",
            spec.display_name
        );
    }
    let after = owned(deployment, Some(instance)).await?;
    if !probe_target_valid(&after, source_id, &expected)?
        || before[0]["State"]["Pid"] != after[0]["State"]["Pid"]
        || before[0]["State"]["StartedAt"] != after[0]["State"]["StartedAt"]
    {
        bail!(
            "{} readiness source changed during observation",
            spec.display_name
        );
    }
    Ok(())
}

fn overlaps(a: Ipv4Addr, b: Ipv4Addr) -> bool {
    a == b || a.is_unspecified() || b.is_unspecified()
}

fn proc_ip(value: &str, ipv6: bool) -> Result<Option<Ipv4Addr>> {
    if !ipv6 {
        return Ok(Some(Ipv4Addr::from(
            u32::from_str_radix(value, 16)?.to_le_bytes(),
        )));
    }
    if value.len() != 32 {
        bail!("invalid IPv6 socket table address");
    }
    let mut bytes = [0; 16];
    for i in 0..4 {
        bytes[i * 4..i * 4 + 4]
            .copy_from_slice(&u32::from_str_radix(&value[i * 8..i * 8 + 8], 16)?.to_le_bytes());
    }
    let ip = Ipv6Addr::from(bytes);
    Ok(if ip.is_unspecified() {
        Some(Ipv4Addr::UNSPECIFIED)
    } else {
        ip.to_ipv4_mapped()
    })
}

fn listener_inodes(endpoint: Endpoint) -> Result<HashSet<u64>> {
    let mut inodes = HashSet::new();
    for (suffix, ipv6) in [("", false), ("6", true)] {
        let path = format!("/proc/net/tcp{suffix}");
        let text = match std::fs::read_to_string(path) {
            Ok(v) => v,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        for line in text.lines().skip(1) {
            let fields = line.split_whitespace().collect::<Vec<_>>();
            if fields.len() < 10 || fields[3] != "0A" {
                continue;
            }
            let Some((ip, port)) = fields[1].split_once(':') else {
                continue;
            };
            if u16::from_str_radix(port, 16)? != endpoint.port {
                continue;
            }
            if proc_ip(ip, ipv6)?.is_some_and(|ip| overlaps(ip, endpoint.ip)) {
                inodes.insert(fields[9].parse()?);
            }
        }
    }
    Ok(inodes)
}

async fn owned_socket_inodes(id: &str, expected: &ProtocolConfig) -> Result<HashSet<u64>> {
    let before: Vec<Value> = serde_json::from_str(&crate::docker::cmd(&["inspect", id]).await?)?;
    let before = before.first().context("missing existing mail worker")?;
    if !running(before)
        || !matches(before, expected)
        || before["HostConfig"]["NetworkMode"] != "host"
        || !["", "private"].contains(
            &before["HostConfig"]["PidMode"]
                .as_str()
                .unwrap_or("invalid"),
        )
    {
        bail!("existing mail worker has unexpected network, process or configuration ownership");
    }
    const SCRIPT: &str = r#"import json,pathlib,os
out=set();count=0
for proc in pathlib.Path('/proc').iterdir():
 if not proc.name.isdigit():continue
 try:
  for fd in (proc/'fd').iterdir():
   count+=1
   if count>4096:raise RuntimeError('worker fd inspection budget exceeded')
   try:target=os.readlink(fd)
   except FileNotFoundError:continue
   if target.startswith('socket:[') and target.endswith(']'):out.add(int(target[8:-1]))
 except FileNotFoundError:continue
print(json.dumps(sorted(out)))"#;
    let sockets: HashSet<u64> = serde_json::from_str(
        &crate::docker::cmd(&["exec", id, "python3", "-B", "-c", SCRIPT]).await?,
    )?;
    let after: Vec<Value> = serde_json::from_str(&crate::docker::cmd(&["inspect", id]).await?)?;
    let after = after.first().context("existing mail worker disappeared")?;
    if !running(after)
        || before["State"]["Pid"] != after["State"]["Pid"]
        || before["State"]["StartedAt"] != after["State"]["StartedAt"]
        || before["Id"] != after["Id"]
    {
        bail!("existing mail worker changed during socket inspection");
    }
    Ok(sockets)
}

fn classify_bind_result(
    endpoint: Endpoint,
    result: std::io::Result<std::net::TcpListener>,
) -> Result<()> {
    match result {
        Ok(socket) => {
            drop(socket);
            Ok(())
        }
        // Workaround: the manager process may run without root/CAP_NET_BIND_SERVICE while
        // the managed Dovecot container receives `--cap-add NET_BIND_SERVICE` for privileged
        // TCP ports (< 1024, including standard POP3 110/995 and IMAP 143/993). Host IP
        // ownership is already verified by binding `(bind_ip, 0)` in `preflight`, and foreign
        // TCP listeners were already checked via `/proc/net/tcp{,6}`. Do NOT remove this branch
        // or privileged-port preflight will fail for non-root managers.
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied && endpoint.port < 1024 => {
            Ok(())
        }
        Err(err) => Err(err).with_context(|| {
            format!(
                "config.{}: TCP {}:{} is unavailable",
                endpoint.role, endpoint.ip, endpoint.port
            )
        }),
    }
}

fn check_endpoint(endpoint: Endpoint, own_sockets: &HashSet<u64>) -> Result<()> {
    let listeners = listener_inodes(endpoint)?;
    let foreign = listeners.difference(own_sockets).next().is_some();
    let has_owned = listeners.intersection(own_sockets).next().is_some();
    if foreign {
        bail!(
            "config.{}: another TCP listener conflicts with {}:{}",
            endpoint.role,
            endpoint.ip,
            endpoint.port
        );
    }
    if has_owned {
        return Ok(());
    }
    classify_bind_result(
        endpoint,
        std::net::TcpListener::bind((endpoint.ip, endpoint.port)),
    )
}

pub async fn preflight(
    config: &MailConfig,
    own: Option<ProtocolConfig>,
    own_id: Option<&str>,
) -> Result<()> {
    let address_check = std::net::TcpListener::bind((config.bind_ip.as_str(), 0))
        .context("config.bind_ip: address is not available on this host")?;
    drop(address_check);
    let own_sockets = if let (Some(old), Some(id)) = (own.as_ref(), own_id) {
        owned_socket_inodes(id, old)
            .await
            .context("could not identify existing mail sockets before restart")?
    } else {
        HashSet::new()
    };
    for endpoint in config.endpoints()? {
        check_endpoint(endpoint, &own_sockets)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_SPEC: MailSpec = MailSpec {
        role_id: "sample_mail",
        display_name: "Sample Mail",
        instance_id: "sample-mail",
        profile: "pop3",
        rfc_label: "RFC 1939 POP3",
        default_port: 110,
        default_tls_port: 995,
        scheme: "pop3",
        tls_scheme: "pop3s",
        starttls_command: "STLS",
        list_case: "LIST_RETR",
        path: "pop3",
        worker_entry: "run_pop_server.py",
        example_port: 11110,
        example_tls_port: 11995,
    };

    #[test]
    fn resource_matching_enforces_exact_dovecot_caps_and_security_boundaries() {
        let priv_cfg = MailConfig::default_for(&SAMPLE_SPEC);
        let valid_priv = json!({
            "Config": {
                "User": "0:0",
                "Labels": {
                    "io.protocol-target-lab.mail-response-schema": "1",
                    "io.protocol-target-lab.mail-client-schema": "1",
                    "io.protocol-target-lab.dovecot-version": DOVECOT_VERSION,
                    "io.protocol-target-lab.tls-scenarios": "1"
                }
            },
            "HostConfig": {
                "NetworkMode": "host",
                "Privileged": false,
                "IpcMode": "private",
                "PidMode": "",
                "CapDrop": ["ALL"],
                "CapAdd": ["CHOWN", "DAC_OVERRIDE", "NET_BIND_SERVICE", "SETGID", "SETUID"]
            }
        });
        assert!(matches_resource(&priv_cfg, &valid_priv));

        let mut extra_cap = valid_priv.clone();
        extra_cap["HostConfig"]["CapAdd"] = json!([
            "CHOWN",
            "DAC_OVERRIDE",
            "NET_BIND_SERVICE",
            "SETGID",
            "SETUID",
            "SYS_CHROOT"
        ]);
        assert!(!matches_resource(&priv_cfg, &extra_cap));

        let mut bad_priv = valid_priv.clone();
        bad_priv["HostConfig"]["Privileged"] = json!(true);
        assert!(!matches_resource(&priv_cfg, &bad_priv));

        let high_cfg = MailConfig {
            port: 11110,
            tls_enabled: false,
            ..priv_cfg.clone()
        };
        assert!(!matches_resource(&high_cfg, &valid_priv));

        let mut valid_high = valid_priv.clone();
        valid_high["HostConfig"]["CapAdd"] = json!(["CHOWN", "DAC_OVERRIDE", "SETGID", "SETUID"]);
        assert!(matches_resource(&high_cfg, &valid_high));

        let mut args_priv = vec![];
        service_args(&SAMPLE_SPEC, &priv_cfg, "img".into(), &mut args_priv).unwrap();
        assert!(args_priv.contains(&"NET_BIND_SERVICE".to_string()));
        assert!(!args_priv.contains(&"SYS_CHROOT".to_string()));

        let mut args_high = vec![];
        service_args(&SAMPLE_SPEC, &high_cfg, "img".into(), &mut args_high).unwrap();
        assert!(!args_high.contains(&"NET_BIND_SERVICE".to_string()));
        assert!(args_high.contains(&"SETUID".to_string()));
    }

    #[test]
    fn preflight_detects_foreign_tcp_conflicts_and_privileged_permission_denied() {
        let tcp = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = tcp.local_addr().unwrap().port();
        let ep = Endpoint {
            role: "port",
            ip: Ipv4Addr::LOCALHOST,
            port,
        };
        let inodes = listener_inodes(ep).unwrap();
        assert_eq!(inodes.len(), 1);
        check_endpoint(ep, &inodes).unwrap();
        assert!(check_endpoint(ep, &HashSet::new()).is_err());

        let low = Endpoint {
            role: "port",
            ip: Ipv4Addr::LOCALHOST,
            port: 110,
        };
        let high = Endpoint {
            role: "tls_port",
            ip: Ipv4Addr::LOCALHOST,
            port: 11995,
        };
        assert!(
            classify_bind_result(
                low,
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "permission denied"
                ))
            )
            .is_ok()
        );
        assert!(
            classify_bind_result(
                high,
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "permission denied"
                ))
            )
            .is_err()
        );
        assert!(
            classify_bind_result(
                low,
                Err(std::io::Error::new(
                    std::io::ErrorKind::AddrInUse,
                    "address in use"
                ))
            )
            .is_err()
        );
    }
}
