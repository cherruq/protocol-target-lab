use super::config::{Endpoint, PATH, SmtpConfig};
use crate::docker::{command, container_id, matches, owned, running};
use crate::model::ProtocolConfig;
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    net::{Ipv4Addr, Ipv6Addr},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpStream,
};

const MAX_REPLY_LINE_BYTES: usize = 8192;

pub fn service_args(
    config: &SmtpConfig,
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
        "--config-json".into(),
        serde_json::to_string(config)?,
    ]);
    Ok(())
}

pub fn has_required_labels(value: &Value) -> bool {
    let labels = &value["Config"]["Labels"];
    labels["io.protocol-target-lab.smtp-response-schema"] == "1"
        && labels["io.protocol-target-lab.smtp-client-schema"] == "1"
        && labels["io.protocol-target-lab.aiosmtpd-version"] == "1.4.6"
        && labels["io.protocol-target-lab.tls-scenarios"] == "1"
}

pub fn matches_resource(config: &SmtpConfig, value: &Value) -> bool {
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

async fn read_smtp_reply<R: tokio::io::AsyncBufRead + Unpin>(
    reader: &mut R,
) -> Result<(String, Vec<String>)> {
    let mut lines = Vec::new();
    let mut code = String::new();
    for _ in 0..32 {
        let mut raw = Vec::new();
        let n = reader
            .take((MAX_REPLY_LINE_BYTES + 1) as u64)
            .read_until(b'\n', &mut raw)
            .await?;
        if n == 0 {
            bail!("SMTP readiness closed connection unexpectedly");
        }
        if raw.len() > MAX_REPLY_LINE_BYTES {
            bail!("SMTP readiness reply line exceeded {MAX_REPLY_LINE_BYTES} bytes");
        }
        let line = String::from_utf8(raw).context("SMTP readiness reply was not valid UTF-8")?;
        let trimmed = line.trim_end_matches(['\r', '\n']);
        let bytes = trimmed.as_bytes();
        if bytes.len() < 4
            || !bytes[..3].iter().all(u8::is_ascii_digit)
            || !matches!(bytes[3], b' ' | b'-')
        {
            bail!("SMTP readiness received malformed reply line");
        }
        let line_code = &trimmed[..3];
        if code.is_empty() {
            code = line_code.to_string();
        } else if line_code != code {
            bail!("SMTP readiness received inconsistent reply codes ({code} vs {line_code})");
        }
        lines.push(trimmed.to_string());
        if bytes[3] == b' ' {
            return Ok((code, lines));
        }
    }
    bail!("SMTP readiness reply exceeded 32 lines")
}

async fn probe_wire(config: &SmtpConfig) -> Result<()> {
    let address = format!("{}:{}", config.probe_ip(), config.port);
    tokio::time::timeout(Duration::from_secs(2), async {
        let stream = TcpStream::connect(&address).await?;
        let (read_half, mut write_half) = stream.into_split();
        let mut reader = BufReader::new(read_half);

        let (banner_code, banner_lines) = read_smtp_reply(&mut reader).await?;
        if banner_code != "220" || !banner_lines.iter().any(|l| l.contains(&config.hostname)) {
            bail!("SMTP readiness banner did not match configured hostname");
        }

        write_half
            .write_all(b"EHLO probe.protocol-target-lab.test\r\n")
            .await?;
        write_half.flush().await?;
        let (ehlo_code, ehlo_lines) = read_smtp_reply(&mut reader).await?;
        if ehlo_code != "250" || !ehlo_lines.iter().any(|l| l.contains(&config.hostname)) {
            bail!("SMTP readiness EHLO did not match configured hostname");
        }
        let expected_size = format!("SIZE {}", config.max_message_bytes);
        if !ehlo_lines.iter().any(|l| l.contains(&expected_size)) {
            bail!("SMTP readiness EHLO did not advertise expected SIZE");
        }
        let has_auth = ehlo_lines
            .iter()
            .any(|l| l.starts_with("250-AUTH") || l.starts_with("250 AUTH"));
        if has_auth != config.auth_mode.enabled() {
            bail!("SMTP readiness EHLO AUTH capability did not match auth_mode");
        }

        let _ = write_half.write_all(b"QUIT\r\n").await;
        let _ = write_half.flush().await;
        Ok(())
    })
    .await
    .context("SMTP readiness timed out")?
}

async fn probe_with_client(
    config: &SmtpConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
    before: &Value,
    expected: &ProtocolConfig,
) -> Result<()> {
    // Redact password before passing --config-json to --health (health probe never uses password).
    let mut health_config = config.clone();
    health_config.password = "[REDACTED]".into();
    let args = vec![
        "exec".into(),
        source_id.into(),
        "python3".into(),
        "/opt/protocol-target-lab/client.py".into(),
        "--host".into(),
        config.probe_ip().into(),
        "--port".into(),
        config.port.to_string(),
        "--path".into(),
        PATH.into(),
        "--config-json".into(),
        serde_json::to_string(&health_config)?,
        "--health".into(),
    ];
    let output = tokio::time::timeout(Duration::from_secs(4), command(&args))
        .await
        .context("SMTP readiness timed out")??;
    let report: Value = serde_json::from_str(output.trim()).context("SMTP health output")?;
    if report["passed"] != true {
        bail!("SMTP readiness did not verify actual response");
    }
    let after = owned(deployment, Some(instance)).await?;
    if !probe_target_valid(&after, source_id, expected)?
        || before["State"]["Pid"] != after[0]["State"]["Pid"]
        || before["State"]["StartedAt"] != after[0]["State"]["StartedAt"]
    {
        bail!("SMTP readiness source changed during observation");
    }
    Ok(())
}

pub async fn probe(
    config: &SmtpConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    // Check container liveness and ownership first so exited workers fail fast.
    let expected = ProtocolConfig::Smtp(config.clone());
    let before = owned(deployment, Some(instance)).await?;
    if !probe_target_valid(&before, source_id, &expected)? {
        bail!("SMTP readiness target is not running or changed");
    }
    if config.starttls_enabled {
        return probe_with_client(
            config, deployment, instance, source_id, &before[0], &expected,
        )
        .await;
    }
    probe_wire(config).await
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

async fn owned_socket_inodes(id: &str, config: &SmtpConfig) -> Result<HashSet<u64>> {
    let before: Vec<Value> = serde_json::from_str(&crate::docker::cmd(&["inspect", id]).await?)?;
    let before = before.first().context("missing existing SMTP worker")?;
    let expected: ProtocolConfig = config.clone().into();
    if !running(before)
        || !matches(before, &expected)
        || before["HostConfig"]["NetworkMode"] != "host"
        || !["", "private"].contains(
            &before["HostConfig"]["PidMode"]
                .as_str()
                .unwrap_or("invalid"),
        )
    {
        bail!("existing SMTP worker has unexpected network, process or configuration ownership");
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
    let after = after.first().context("existing SMTP worker disappeared")?;
    if !running(after)
        || before["State"]["Pid"] != after["State"]["Pid"]
        || before["State"]["StartedAt"] != after["State"]["StartedAt"]
        || before["Id"] != after["Id"]
    {
        bail!("existing SMTP worker changed during socket inspection");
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
        // the managed SMTP container receives `--cap-add NET_BIND_SERVICE` for privileged
        // ports (< 1024, including standard RFC 5321 port 25). Host IP ownership is already
        // verified by binding `(bind_ip, 0)` in `preflight`, and foreign listeners were
        // already checked via `/proc/net/tcp{,6}`. Do NOT remove this branch or privileged-port
        // preflight will fail for non-root managers.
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
    config: &SmtpConfig,
    own: Option<&SmtpConfig>,
    own_id: Option<&str>,
) -> Result<()> {
    let address_check = std::net::TcpListener::bind((config.bind_ip.as_str(), 0))
        .context("config.bind_ip: address is not available on this host")?;
    drop(address_check);
    let own_sockets = if let (Some(old), Some(id)) = (own, own_id) {
        owned_socket_inodes(id, old)
            .await
            .context("could not identify existing SMTP sockets before restart")?
    } else {
        HashSet::new()
    };
    check_endpoint(config.endpoint()?, &own_sockets)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_matching_enforces_security_boundaries_and_caps() {
        let default_priv = SmtpConfig::default(); // port 25 (< 1024)
        let valid_privileged = json!({
            "Config": {
                "User": "0:0",
                "Labels": {
                    "io.protocol-target-lab.smtp-response-schema": "1",
                    "io.protocol-target-lab.smtp-client-schema": "1",
                    "io.protocol-target-lab.aiosmtpd-version": "1.4.6",
                    "io.protocol-target-lab.tls-scenarios": "1"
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
        assert!(matches_resource(&default_priv, &valid_privileged));

        let mut priv_bad = valid_privileged.clone();
        priv_bad["HostConfig"]["Privileged"] = json!(true);
        assert!(!matches_resource(&default_priv, &priv_bad));

        let mut pid_host = valid_privileged.clone();
        pid_host["HostConfig"]["PidMode"] = json!("host");
        assert!(!matches_resource(&default_priv, &pid_host));

        let high_port = SmtpConfig {
            port: 2525,
            ..SmtpConfig::default()
        };
        assert!(!matches_resource(&high_port, &valid_privileged));
        let mut valid_unprivileged = valid_privileged.clone();
        valid_unprivileged["Config"]["User"] = json!("65532:65532");
        valid_unprivileged["HostConfig"]["CapAdd"] = json!(null);
        assert!(matches_resource(&high_port, &valid_unprivileged));

        let mut args_priv = vec![];
        service_args(&default_priv, "img".into(), &mut args_priv).unwrap();
        assert!(args_priv.contains(&"--cap-drop".to_string()));
        assert!(args_priv.contains(&"NET_BIND_SERVICE".to_string()));
        assert!(args_priv.contains(&"0:0".to_string()));

        let mut args_high = vec![];
        service_args(&high_port, "img".into(), &mut args_high).unwrap();
        assert!(args_high.contains(&"65532:65532".to_string()));
        assert!(!args_high.contains(&"NET_BIND_SERVICE".to_string()));
    }

    #[test]
    fn preflight_detects_foreign_tcp_conflicts() {
        let tcp = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = tcp.local_addr().unwrap().port();
        let endpoint = Endpoint {
            role: "port",
            ip: Ipv4Addr::LOCALHOST,
            port,
        };
        let inodes = listener_inodes(endpoint).unwrap();
        assert_eq!(inodes.len(), 1);
        check_endpoint(endpoint, &inodes).unwrap();
        assert!(check_endpoint(endpoint, &HashSet::new()).is_err());
    }

    #[test]
    fn privileged_port_permission_denied_is_allowed_but_addr_in_use_and_high_ports_fail() {
        let low = Endpoint {
            role: "port",
            ip: Ipv4Addr::LOCALHOST,
            port: 25,
        };
        let high = Endpoint {
            role: "port",
            ip: Ipv4Addr::LOCALHOST,
            port: 2525,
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
        assert!(
            classify_bind_result(
                high,
                Err(std::io::Error::new(
                    std::io::ErrorKind::AddrInUse,
                    "address in use"
                ))
            )
            .is_err()
        );
    }

    #[tokio::test]
    async fn read_smtp_reply_handles_multiline_non_ascii_and_bounds_without_panicking() {
        let mut ok_reader = BufReader::new(
            &b"250-mail.protocol-target-lab.test\r\n250-SIZE 65536\r\n250 HELP\r\n"[..],
        );
        let (code, lines) = read_smtp_reply(&mut ok_reader).await.unwrap();
        assert_eq!(code, "250");
        assert_eq!(lines.len(), 3);

        for invalid in [
            &b"\xf0\x9f\x8e\x89\r\n"[..], // 4-byte non-ASCII UTF-8 (would panic if sliced blindly)
            &b"\xc3\xa9\xc3\xa9\r\n"[..], // multibyte UTF-8 across byte 3
            &b"\xff\xfe\xfd\xfc\r\n"[..], // invalid UTF-8
            &b"250*bad\r\n"[..],          // invalid separator
            &b"abc ok\r\n"[..],           // non-digit code
            &b"250-first\r\n251 second\r\n"[..], // mismatched continuation code
        ] {
            let mut reader = BufReader::new(invalid);
            assert!(read_smtp_reply(&mut reader).await.is_err());
        }

        let mut huge = vec![b'A'; MAX_REPLY_LINE_BYTES + 16];
        huge.extend_from_slice(b"\r\n");
        let mut huge_reader = BufReader::new(&huge[..]);
        assert!(read_smtp_reply(&mut huge_reader).await.is_err());
    }
}
