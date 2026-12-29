use super::config::{Endpoint, ResponseMode, SoapConfig, SoapVersion};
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
    config: &SoapConfig,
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
    labels["io.protocol-target-lab.soap-response-schema"] == "1"
        && labels["io.protocol-target-lab.soap-client-schema"] == "1"
        && labels["io.protocol-target-lab.tls-scenarios"] == "1"
}

pub fn matches_resource(config: &SoapConfig, value: &Value) -> bool {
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

async fn probe_wire(config: &SoapConfig) -> Result<()> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(2))
        .build()?;
    let base = format!("http://{}:{}", config.probe_ip(), config.port);
    let wsdl_resp = client
        .get(format!("{base}{}?wsdl", config.service_path))
        .send()
        .await?;
    if wsdl_resp.status() != 200 {
        bail!("SOAP WSDL readiness returned HTTP {}", wsdl_resp.status());
    }
    let wsdl_text = wsdl_resp.text().await?;
    if !wsdl_text.contains("<wsdl:definitions") || !wsdl_text.contains("LabSoapService") {
        bail!("SOAP WSDL readiness body did not contain expected WSDL definitions");
    }

    let (ct, body) = match config.soap_version {
        SoapVersion::V1_2 => (
            "application/soap+xml; charset=utf-8",
            r#"<?xml version="1.0" encoding="utf-8"?><env:Envelope xmlns:env="http://www.w3.org/2003/05/soap-envelope"><env:Body><lab:Ping xmlns:lab="http://protocol-target-lab.test/soap/v1"/></env:Body></env:Envelope>"#,
        ),
        SoapVersion::V1_1 | SoapVersion::Both => (
            "text/xml; charset=utf-8",
            r#"<?xml version="1.0" encoding="utf-8"?><soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/"><soap:Body><lab:Ping xmlns:lab="http://protocol-target-lab.test/soap/v1"/></soap:Body></soap:Envelope>"#,
        ),
    };
    let post_resp = client
        .post(format!("{base}{}", config.service_path))
        .header("Content-Type", ct)
        .body(body)
        .send()
        .await?;
    let status = post_resp.status().as_u16();
    let text = post_resp.text().await?;
    match config.response_mode {
        ResponseMode::Normal => {
            if status != 200 || !text.contains("<lab:status>pong</lab:status>") {
                bail!("SOAP Ping readiness did not return 200 pong");
            }
        }
        ResponseMode::SoapFault => {
            if status != 500 || !text.contains("Fault") {
                bail!("SOAP soap_fault readiness did not return 500 SOAP Fault");
            }
        }
        ResponseMode::HttpError => {
            if status != 503 {
                bail!("SOAP http_error readiness did not return HTTP 503");
            }
        }
        ResponseMode::MalformedXml => {
            if status != 200 || !text.contains("MalformedResponse") {
                bail!("SOAP malformed_xml readiness did not return expected malformed payload");
            }
        }
    }
    Ok(())
}

async fn probe_with_client(
    config: &SoapConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
    before: &Value,
    expected: &ProtocolConfig,
) -> Result<()> {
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
        config.service_path.clone(),
        "--config-json".into(),
        serde_json::to_string(config)?,
        "--health".into(),
    ];
    let output = tokio::time::timeout(Duration::from_secs(3), command(&args))
        .await
        .context("SOAP readiness timed out")??;
    let report: Value = serde_json::from_str(output.trim()).context("SOAP health output")?;
    if report["passed"] != true {
        bail!("SOAP readiness did not verify actual response");
    }
    let after = owned(deployment, Some(instance)).await?;
    if !probe_target_valid(&after, source_id, expected)?
        || before["State"]["Pid"] != after[0]["State"]["Pid"]
        || before["State"]["StartedAt"] != after[0]["State"]["StartedAt"]
    {
        bail!("SOAP readiness source changed during observation");
    }
    Ok(())
}

pub async fn probe(
    config: &SoapConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    // Check container liveness and ownership first so exited workers fail fast.
    let expected = ProtocolConfig::Soap(config.clone());
    let before = owned(deployment, Some(instance)).await?;
    if !probe_target_valid(&before, source_id, &expected)? {
        bail!("SOAP readiness target is not running or changed");
    }
    if config.tls_enabled {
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

async fn owned_socket_inodes(id: &str, config: &SoapConfig) -> Result<HashSet<u64>> {
    let before: Vec<Value> = serde_json::from_str(&crate::docker::cmd(&["inspect", id]).await?)?;
    let before = before.first().context("missing existing SOAP worker")?;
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
        bail!("existing SOAP worker has unexpected network, process or configuration ownership");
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
    let after = after.first().context("existing SOAP worker disappeared")?;
    if !running(after)
        || before["State"]["Pid"] != after["State"]["Pid"]
        || before["State"]["StartedAt"] != after["State"]["StartedAt"]
        || before["Id"] != after["Id"]
    {
        bail!("existing SOAP worker changed during socket inspection");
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
        // the managed SOAP container receives `--cap-add NET_BIND_SERVICE` for privileged
        // ports (< 1024). Host IP ownership is already verified by binding `(bind_ip, 0)`
        // in `preflight`, and foreign listeners were already checked via `/proc/net/tcp{,6}`.
        // Do NOT remove this branch or privileged-port preflight will fail for non-root managers.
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
    config: &SoapConfig,
    own: Option<&SoapConfig>,
    own_id: Option<&str>,
) -> Result<()> {
    let address_check = std::net::TcpListener::bind((config.bind_ip.as_str(), 0))
        .context("config.bind_ip: address is not available on this host")?;
    drop(address_check);
    let own_sockets = if let (Some(old), Some(id)) = (own, own_id) {
        owned_socket_inodes(id, old)
            .await
            .context("could not identify existing SOAP sockets before restart")?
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

    #[test]
    fn resource_matching_enforces_security_boundaries_and_caps() {
        let normal = SoapConfig::default();
        let valid_unprivileged = json!({
            "Config": {
                "User": "65532:65532",
                "Labels": {
                    "io.protocol-target-lab.soap-response-schema": "1",
                    "io.protocol-target-lab.soap-client-schema": "1",
                    "io.protocol-target-lab.tls-scenarios": "1"
                }
            },
            "HostConfig": {
                "NetworkMode": "host",
                "Privileged": false,
                "IpcMode": "private",
                "PidMode": "",
                "CapDrop": ["ALL"],
                "CapAdd": null
            }
        });
        assert!(matches_resource(&normal, &valid_unprivileged));

        let mut priv_bad = valid_unprivileged.clone();
        priv_bad["HostConfig"]["Privileged"] = json!(true);
        assert!(!matches_resource(&normal, &priv_bad));

        let mut pid_host = valid_unprivileged.clone();
        pid_host["HostConfig"]["PidMode"] = json!("host");
        assert!(!matches_resource(&normal, &pid_host));

        let mut extra_cap = valid_unprivileged.clone();
        extra_cap["HostConfig"]["CapAdd"] = json!(["NET_BIND_SERVICE"]);
        assert!(!matches_resource(&normal, &extra_cap));

        let privileged_port = SoapConfig {
            port: 80,
            ..SoapConfig::default()
        };
        assert!(!matches_resource(&privileged_port, &valid_unprivileged));
        let mut valid_privileged = valid_unprivileged.clone();
        valid_privileged["Config"]["User"] = json!("0:0");
        valid_privileged["HostConfig"]["CapAdd"] = json!(["NET_BIND_SERVICE"]);
        assert!(matches_resource(&privileged_port, &valid_privileged));

        let mut args = vec![];
        service_args(&privileged_port, "img".into(), &mut args).unwrap();
        assert!(args.contains(&"--cap-drop".to_string()));
        assert!(args.contains(&"NET_BIND_SERVICE".to_string()));
        assert!(args.contains(&"0:0".to_string()));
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
            port: 80,
        };
        let high = Endpoint {
            role: "port",
            ip: Ipv4Addr::LOCALHOST,
            port: 8080,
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
}
