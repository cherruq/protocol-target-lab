use super::config::{Endpoint, NtpServerConfig, NtpServerSpec};
use crate::docker::{command, container_id, matches, owned, running};
use crate::model::ProtocolConfig;
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    net::{Ipv4Addr, Ipv6Addr},
    time::Duration,
};

pub fn service_args(
    spec: &NtpServerSpec,
    config: &NtpServerConfig,
    immutable_image: String,
    args: &mut Vec<String>,
) -> Result<()> {
    args.extend([
        "--cap-drop".into(),
        "ALL".into(),
        "--ipc".into(),
        "private".into(),
    ]);
    if config.needs_privileged_port() {
        args.extend([
            "--user".into(),
            "0:0".into(),
            "--cap-add".into(),
            "NET_BIND_SERVICE".into(),
        ]);
    } else {
        args.extend(["--user".into(), "65532:65532".into()]);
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
    labels["io.protocol-target-lab.ntp-response-schema"] == "1"
        && labels["io.protocol-target-lab.ntp-client-schema"] == "1"
        && labels["io.protocol-target-lab.chrony-version"] == "4.9"
        && labels["io.protocol-target-lab.ntplib-version"] == "0.4.0"
}

pub fn matches_resource(config: &NtpServerConfig, value: &Value) -> bool {
    let cap_add = &value["HostConfig"]["CapAdd"];
    let caps_ok = if config.needs_privileged_port() {
        value["Config"]["User"] == "0:0"
            && (*cap_add == json!(["NET_BIND_SERVICE"])
                || *cap_add == json!(["CAP_NET_BIND_SERVICE"]))
    } else {
        value["Config"]["User"] == "65532:65532"
            && (cap_add.is_null() || cap_add.as_array().is_some_and(|a| a.is_empty()))
    };
    value["HostConfig"]["NetworkMode"] == "host"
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
    spec: &NtpServerSpec,
    config: &NtpServerConfig,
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
    let args = vec![
        "exec".into(),
        source_id.into(),
        "python3".into(),
        "-u".into(),
        "/opt/protocol-target-lab/ntp_verify.py".into(),
        "--profile".into(),
        spec.profile.into(),
        "--host".into(),
        config.probe_ip().into(),
        "--port".into(),
        config.port.to_string(),
        "--path".into(),
        spec.path.into(),
        "--config-json".into(),
        serde_json::to_string(config)?,
        "--health".into(),
    ];
    let output = tokio::time::timeout(Duration::from_secs(5), command(&args))
        .await
        .with_context(|| format!("{} readiness timed out", spec.display_name))??;
    let report: Value = serde_json::from_str(output.trim())
        .with_context(|| format!("{} health output", spec.display_name))?;
    if report["passed"] != true {
        bail!(
            "{} readiness did not verify actual NTP response",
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
        let path = format!("/proc/net/udp{suffix}");
        let text = match std::fs::read_to_string(path) {
            Ok(v) => v,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        for line in text.lines().skip(1) {
            let fields = line.split_whitespace().collect::<Vec<_>>();
            if fields.len() < 10 {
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
    let before = before.first().context("missing existing NTP worker")?;
    if !running(before)
        || !matches(before, expected)
        || before["HostConfig"]["NetworkMode"] != "host"
        || !["", "private"].contains(
            &before["HostConfig"]["PidMode"]
                .as_str()
                .unwrap_or("invalid"),
        )
    {
        bail!("existing NTP worker has unexpected network, process or configuration ownership");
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
    let after = after.first().context("existing NTP worker disappeared")?;
    if !running(after)
        || before["State"]["Pid"] != after["State"]["Pid"]
        || before["State"]["StartedAt"] != after["State"]["StartedAt"]
        || before["Id"] != after["Id"]
    {
        bail!("existing NTP worker changed during socket inspection");
    }
    Ok(sockets)
}

fn classify_bind_result(
    endpoint: Endpoint,
    result: std::io::Result<std::net::UdpSocket>,
) -> Result<()> {
    match result {
        Ok(socket) => {
            drop(socket);
            Ok(())
        }
        // Workaround: the manager process may run without root/CAP_NET_BIND_SERVICE while
        // the managed NTP/SNTP container receives `--cap-add NET_BIND_SERVICE` for privileged
        // UDP ports (< 1024, including standard NTP port 123). Host IP ownership is already
        // verified by binding `(bind_ip, 0)` in `preflight`, and foreign UDP listeners were
        // already checked via `/proc/net/udp{,6}`. Do NOT remove this branch or privileged-port
        // preflight will fail for non-root managers.
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied && endpoint.port < 1024 => {
            Ok(())
        }
        Err(err) => Err(err).with_context(|| {
            format!(
                "config.{}: UDP {}:{} is unavailable",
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
            "config.{}: another UDP listener conflicts with {}:{}",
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
        std::net::UdpSocket::bind((endpoint.ip, endpoint.port)),
    )
}

pub async fn preflight(
    config: &NtpServerConfig,
    own: Option<ProtocolConfig>,
    own_id: Option<&str>,
) -> Result<()> {
    let address_check = std::net::UdpSocket::bind((config.bind_ip.as_str(), 0))
        .context("config.bind_ip: address is not available on this host")?;
    drop(address_check);
    let own_sockets = if let (Some(old), Some(id)) = (own.as_ref(), own_id) {
        owned_socket_inodes(id, old)
            .await
            .context("could not identify existing NTP sockets before restart")?
    } else {
        HashSet::new()
    };
    check_endpoint(config.endpoint()?, &own_sockets)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_SPEC: NtpServerSpec = NtpServerSpec {
        role_id: "sample_ntp_daemon",
        display_name: "Sample NTP",
        instance_id: "sample-ntp",
        profile: "ntp",
        rfc_label: "RFC 5905 NTPv4",
        default_port: 123,
        path: "ntp-udp",
        scheme: "ntp",
        worker_entry: "run_ntp_daemon.py",
    };

    #[test]
    fn resource_matching_enforces_security_boundaries_and_caps() {
        let priv_cfg = NtpServerConfig::default_for(&SAMPLE_SPEC);
        let valid_privileged = json!({
            "Config": {
                "User": "0:0",
                "Labels": {
                    "io.protocol-target-lab.ntp-response-schema": "1",
                    "io.protocol-target-lab.ntp-client-schema": "1",
                    "io.protocol-target-lab.chrony-version": "4.9",
                    "io.protocol-target-lab.ntplib-version": "0.4.0"
                }
            },
            "HostConfig": {
                "NetworkMode": "host",
                "Privileged": false,
                "IpcMode": "private",
                "PidMode": "",
                "CapDrop": ["ALL"],
                "CapAdd": ["NET_BIND_SERVICE"]
            }
        });
        assert!(matches_resource(&priv_cfg, &valid_privileged));

        let mut bad_priv = valid_privileged.clone();
        bad_priv["HostConfig"]["Privileged"] = json!(true);
        assert!(!matches_resource(&priv_cfg, &bad_priv));

        let mut pid_host = valid_privileged.clone();
        pid_host["HostConfig"]["PidMode"] = json!("host");
        assert!(!matches_resource(&priv_cfg, &pid_host));

        let mut sys_time = valid_privileged.clone();
        sys_time["HostConfig"]["CapAdd"] = json!(["NET_BIND_SERVICE", "SYS_TIME"]);
        assert!(!matches_resource(&priv_cfg, &sys_time));

        let high_cfg = NtpServerConfig {
            port: 11230,
            ..priv_cfg.clone()
        };
        assert!(!matches_resource(&high_cfg, &valid_privileged));
        let mut valid_unpriv = valid_privileged.clone();
        valid_unpriv["Config"]["User"] = json!("65532:65532");
        valid_unpriv["HostConfig"]["CapAdd"] = json!(null);
        assert!(matches_resource(&high_cfg, &valid_unpriv));

        let mut args_priv = vec![];
        service_args(&SAMPLE_SPEC, &priv_cfg, "img".into(), &mut args_priv).unwrap();
        assert!(args_priv.contains(&"NET_BIND_SERVICE".to_string()));
        assert!(!args_priv.contains(&"SYS_TIME".to_string()));
        assert!(args_priv.contains(&"0:0".to_string()));

        let mut args_high = vec![];
        service_args(&SAMPLE_SPEC, &high_cfg, "img".into(), &mut args_high).unwrap();
        assert!(args_high.contains(&"65532:65532".to_string()));
        assert!(!args_high.contains(&"NET_BIND_SERVICE".to_string()));
    }

    #[test]
    fn preflight_detects_foreign_udp_conflicts_and_privileged_permission_denied() {
        let udp = std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = udp.local_addr().unwrap().port();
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
            port: 123,
        };
        let high = Endpoint {
            role: "port",
            ip: Ipv4Addr::LOCALHOST,
            port: 11230,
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
