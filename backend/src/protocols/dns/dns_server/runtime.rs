use super::config::{DnsConfig, Endpoint, canonical_name};
use crate::docker::{command, container_id, matches, owned, running};
use crate::model::ProtocolConfig;
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::{
    collections::{BTreeSet, HashSet},
    net::{Ipv4Addr, Ipv6Addr},
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub fn service_args(
    config: &DnsConfig,
    immutable_image: String,
    args: &mut Vec<String>,
) -> Result<()> {
    args.extend([
        immutable_image,
        "--config-json".into(),
        serde_json::to_string(config)?,
        "--internal-bind".into(),
        config.bind_ip.clone(),
        "--internal-port".into(),
        config.port.to_string(),
        "--internal-tls-port".into(),
        config.tls_port.to_string(),
    ]);
    Ok(())
}

pub fn has_required_labels(value: &Value) -> bool {
    let labels = &value["Config"]["Labels"];
    labels["io.protocol-target-lab.tls-scenarios"] == "1"
        && labels["io.protocol-target-lab.dns-response-schema"] == "1"
        && labels["io.protocol-target-lab.dns-client-schema"] == "1"
        && labels["io.protocol-target-lab.dnsmasq-version"] == "2.90"
}

pub fn matches_resource(_: &DnsConfig, value: &Value) -> bool {
    value["HostConfig"]["NetworkMode"] == "host"
        && ["", "private"].contains(&value["HostConfig"]["PidMode"].as_str().unwrap_or("invalid"))
        && has_required_labels(value)
}

fn u16_at(data: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_be_bytes(
        data.get(at..at + 2)
            .context("DNS truncated integer")?
            .try_into()?,
    ))
}

fn name_at(data: &[u8], at: &mut usize) -> Result<String> {
    let mut pos = *at;
    let mut end = None;
    let mut labels = Vec::new();
    let mut seen = HashSet::new();
    // 127 one-byte labels + terminator + a compression pointer need 129 steps.
    // Keep a separate generous work bound as well as cycle/name-length checks.
    loop {
        if !seen.insert(pos) || seen.len() > 256 {
            bail!("DNS compression pointer cycle");
        }
        let size = *data.get(pos).context("DNS truncated name")? as usize;
        if size & 0xc0 == 0xc0 {
            let next = u16_at(data, pos)? as usize & 0x3fff;
            end.get_or_insert(pos + 2);
            pos = next;
        } else if size == 0 {
            *at = end.unwrap_or(pos + 1);
            break;
        } else {
            if size > 63 {
                bail!("DNS invalid label");
            }
            labels.push(
                std::str::from_utf8(
                    data.get(pos + 1..pos + 1 + size)
                        .context("DNS truncated label")?,
                )?
                .to_ascii_lowercase(),
            );
            pos += size + 1;
        }
    }
    let name = labels.join(".");
    if name.len() > 253 {
        bail!("DNS oversized name");
    }
    Ok(name)
}

fn verify(
    data: &[u8],
    id: u16,
    name: &str,
    qtype: u16,
    expected: &BTreeSet<(Vec<u8>, u32)>,
) -> Result<()> {
    let flags = u16_at(data, 2)?;
    if u16_at(data, 0)? != id || flags & 0x8000 == 0 || flags & 0x7a0f != 0 || u16_at(data, 4)? != 1
    {
        bail!("DNS ID, flags, rcode or question count mismatch");
    }
    let mut at = 12;
    if name_at(data, &mut at)? != name || u16_at(data, at)? != qtype || u16_at(data, at + 2)? != 1 {
        bail!("DNS question mismatch");
    }
    at += 4;
    let mut answers = BTreeSet::new();
    for _ in 0..u16_at(data, 6)? {
        let owner = name_at(data, &mut at)?;
        let kind = u16_at(data, at)?;
        let class = u16_at(data, at + 2)?;
        let ttl = u32::from_be_bytes(
            data.get(at + 4..at + 8)
                .context("DNS truncated TTL")?
                .try_into()?,
        );
        let length = u16_at(data, at + 8)? as usize;
        at += 10;
        let value = data.get(at..at + length).context("DNS truncated answer")?;
        if owner != name || kind != qtype || class != 1 {
            bail!("DNS unexpected answer");
        }
        answers.insert((value.to_vec(), ttl));
        at += length;
    }
    if &answers != expected {
        bail!("DNS answer RRset/TTL does not match applied configuration");
    }
    Ok(())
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

async fn probe_wire(config: &DnsConfig) -> Result<()> {
    let first = &config.records[0];
    let name = canonical_name(&first.name);
    let qtype: u16 = if first.record_type == "A" { 1 } else { 28 };
    let mut expected = BTreeSet::new();
    for record in config
        .records
        .iter()
        .filter(|r| canonical_name(&r.name) == name && r.record_type == first.record_type)
    {
        let bytes = if qtype == 1 {
            record
                .value
                .parse::<Ipv4Addr>()
                .context("DNS probe invalid IPv4 record")?
                .octets()
                .to_vec()
        } else {
            record
                .value
                .parse::<Ipv6Addr>()
                .context("DNS probe invalid IPv6 record")?
                .octets()
                .to_vec()
        };
        expected.insert((bytes, record.ttl));
    }
    // Probe TCP before UDP when both are enabled so an unready listener fails
    // immediately with ECONNREFUSED instead of waiting for a UDP timeout.
    let mut transports = Vec::new();
    if config.tcp_enabled {
        transports.push("TCP");
    }
    if config.udp_enabled {
        transports.push("UDP");
    }
    let host = config.probe_ip();
    for transport in transports {
        let id = u16::from_be_bytes(uuid::Uuid::new_v4().as_bytes()[..2].try_into()?);
        let mut packet = vec![];
        for value in [id, 0x0100, 1, 0, 0, 1] {
            packet.extend_from_slice(&value.to_be_bytes());
        }
        for label in name.split('.') {
            packet.push(label.len() as u8);
            packet.extend_from_slice(label.as_bytes());
        }
        packet.push(0);
        packet.extend_from_slice(&qtype.to_be_bytes());
        packet.extend_from_slice(&1u16.to_be_bytes());
        packet.extend_from_slice(&[0, 0, 41, 4, 208, 0, 0, 0, 0, 0, 0]); // EDNS0, 1232 bytes.
        let response = tokio::time::timeout(Duration::from_secs(1), async {
            if transport == "UDP" {
                let socket = tokio::net::UdpSocket::bind("0.0.0.0:0").await?;
                socket.connect((host, config.port)).await?;
                socket.send(&packet).await?;
                let mut bytes = vec![0; 65535];
                let n = socket.recv(&mut bytes).await?;
                bytes.truncate(n);
                Ok::<_, anyhow::Error>(bytes)
            } else {
                let mut socket = tokio::net::TcpStream::connect((host, config.port)).await?;
                socket
                    .write_all(&(packet.len() as u16).to_be_bytes())
                    .await?;
                socket.write_all(&packet).await?;
                let n = socket.read_u16().await? as usize;
                let mut bytes = vec![0; n];
                socket.read_exact(&mut bytes).await?;
                Ok(bytes)
            }
        })
        .await
        .context("DNS readiness timed out")??;
        verify(&response, id, &name, qtype, &expected)
            .with_context(|| format!("DNS {transport} readiness"))?;
    }
    Ok(())
}

async fn probe_with_client(
    config: &DnsConfig,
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
        "--tls-port".into(),
        config.tls_port.to_string(),
        "--config-json".into(),
        serde_json::to_string(config)?,
        "--health".into(),
    ];
    let output = tokio::time::timeout(Duration::from_secs(3), command(&args))
        .await
        .context("DNS readiness timed out")??;
    let report: Value = serde_json::from_str(output.trim()).context("DNS health output")?;
    if report["passed"] != true {
        bail!("DNS readiness did not verify actual response");
    }
    let after = owned(deployment, Some(instance)).await?;
    if !probe_target_valid(&after, source_id, expected)?
        || before["State"]["Pid"] != after[0]["State"]["Pid"]
        || before["State"]["StartedAt"] != after[0]["State"]["StartedAt"]
    {
        bail!("DNS readiness source changed during observation");
    }
    Ok(())
}

pub async fn probe(
    config: &DnsConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    // Check container liveness FIRST so a crashed or exited worker fails fast
    // rather than stalling repeated readiness attempts.
    let expected = ProtocolConfig::Dns(config.clone());
    let before = owned(deployment, Some(instance)).await?;
    if !probe_target_valid(&before, source_id, &expected)? {
        bail!("DNS readiness target is not running or changed");
    }
    if config.tls_enabled || config.response_profile == "legacy-fixtures" {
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
        let path = format!(
            "/proc/net/{}{suffix}",
            endpoint.transport.to_ascii_lowercase()
        );
        let text = match std::fs::read_to_string(path) {
            Ok(v) => v,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        for line in text.lines().skip(1) {
            let fields = line.split_whitespace().collect::<Vec<_>>();
            if fields.len() < 10 || (endpoint.transport == "TCP" && fields[3] != "0A") {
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

async fn owned_socket_inodes(id: &str, config: &DnsConfig) -> Result<HashSet<u64>> {
    let before: Vec<Value> = serde_json::from_str(&crate::docker::cmd(&["inspect", id]).await?)?;
    let before = before.first().context("missing existing DNS worker")?;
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
        bail!("existing DNS worker has unexpected network, process or configuration ownership");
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
    let after = after.first().context("existing DNS worker disappeared")?;
    if !running(after)
        || before["State"]["Pid"] != after["State"]["Pid"]
        || before["State"]["StartedAt"] != after["State"]["StartedAt"]
        || before["Id"] != after["Id"]
    {
        bail!("existing DNS worker changed during socket inspection");
    }
    Ok(sockets)
}

fn check_endpoint(endpoint: Endpoint, own_sockets: &HashSet<u64>) -> Result<()> {
    let listeners = listener_inodes(endpoint)?;
    let foreign = listeners.difference(own_sockets).next().is_some();
    let has_owned = listeners.intersection(own_sockets).next().is_some();
    if foreign {
        bail!(
            "config.{}: another {} listener conflicts with {}:{}",
            endpoint.role,
            endpoint.transport,
            endpoint.ip,
            endpoint.port
        );
    }
    if has_owned {
        return Ok(());
    }
    let result = if endpoint.transport == "TCP" {
        std::net::TcpListener::bind((endpoint.ip, endpoint.port)).map(drop)
    } else {
        std::net::UdpSocket::bind((endpoint.ip, endpoint.port)).map(drop)
    };
    result.with_context(|| {
        format!(
            "config.{}: {} {}:{} is unavailable",
            endpoint.role, endpoint.transport, endpoint.ip, endpoint.port
        )
    })?;
    Ok(())
}

pub async fn preflight(
    config: &DnsConfig,
    own: Option<&DnsConfig>,
    own_id: Option<&str>,
) -> Result<()> {
    let address_check = std::net::TcpListener::bind((config.bind_ip.as_str(), 0))
        .context("config.bind_ip: address is not available on this host")?;
    drop(address_check);
    let own_sockets = if let (Some(old), Some(id)) = (own, own_id) {
        owned_socket_inodes(id, old)
            .await
            .context("could not identify existing DNS sockets before restart")?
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
    use serde_json::json;

    #[test]
    fn maximum_label_count_with_compressed_answer_is_valid() {
        let name = vec!["a"; 127].join(".");
        assert_eq!(name.len(), 253);
        let mut response = vec![];
        for field in [1234u16, 0x8180, 1, 1, 0, 0] {
            response.extend_from_slice(&field.to_be_bytes());
        }
        for label in name.split('.') {
            response.push(label.len() as u8);
            response.extend_from_slice(label.as_bytes());
        }
        response.push(0);
        response.extend_from_slice(&[
            0, 1, 0, 1, 0xc0, 0x0c, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 192, 0, 2, 28,
        ]);
        let expected = BTreeSet::from([(vec![192, 0, 2, 28], 60)]);
        verify(&response, 1234, &name, 1, &expected).unwrap();
    }

    #[test]
    fn compression_and_truncation_fail_closed() {
        let mut at = 0;
        assert!(name_at(&[0xc0, 0], &mut at).is_err());
        let mut at = 0;
        assert!(name_at(&[5, b'a'], &mut at).is_err());
        assert!(verify(&[0; 11], 1, "device.test", 1, &BTreeSet::new()).is_err());
    }

    #[test]
    fn resource_matching_requires_host_network_private_pid_and_dns_labels() {
        let config = DnsConfig::default();
        let valid = json!({
            "HostConfig": {
                "NetworkMode": "host",
                "PidMode": ""
            },
            "Config": {
                "Labels": {
                    "io.protocol-target-lab.tls-scenarios": "1",
                    "io.protocol-target-lab.dns-response-schema": "1",
                    "io.protocol-target-lab.dns-client-schema": "1",
                    "io.protocol-target-lab.dnsmasq-version": "2.90"
                }
            }
        });
        assert!(matches_resource(&config, &valid));

        let mut pid_private = valid.clone();
        pid_private["HostConfig"]["PidMode"] = json!("private");
        assert!(matches_resource(&config, &pid_private));

        for (key, value) in [
            ("NetworkMode", "bridge"),
            ("PidMode", "host"),
            ("PidMode", "container:other"),
        ] {
            let mut bad = valid.clone();
            bad["HostConfig"][key] = json!(value);
            assert!(!matches_resource(&config, &bad), "{key}={value}");
        }

        for label in [
            "io.protocol-target-lab.tls-scenarios",
            "io.protocol-target-lab.dns-response-schema",
            "io.protocol-target-lab.dns-client-schema",
            "io.protocol-target-lab.dnsmasq-version",
        ] {
            let mut bad = valid.clone();
            bad["Config"]["Labels"][label] = json!("wrong");
            assert!(!matches_resource(&config, &bad), "{label}");
        }
    }

    #[test]
    fn probe_target_validation_rejects_stopped_or_replaced_container() {
        let config = DnsConfig::default();
        let expected = ProtocolConfig::from(config);
        let valid = json!({
            "Id": "cid-1",
            "State": {"Running": true},
            "HostConfig": {"NetworkMode": "host", "PidMode": ""},
            "Config": {
                "Labels": {
                    (crate::docker::HASH): expected.fingerprint(),
                    "io.protocol-target-lab.tls-scenarios": "1",
                    "io.protocol-target-lab.dns-response-schema": "1",
                    "io.protocol-target-lab.dns-client-schema": "1",
                    "io.protocol-target-lab.dnsmasq-version": "2.90"
                }
            }
        });
        assert!(probe_target_valid(std::slice::from_ref(&valid), "cid-1", &expected).unwrap());
        assert!(!probe_target_valid(&[], "cid-1", &expected).unwrap());
        assert!(!probe_target_valid(std::slice::from_ref(&valid), "cid-2", &expected).unwrap());
        let mut stopped = valid.clone();
        stopped["State"]["Running"] = json!(false);
        assert!(!probe_target_valid(&[stopped], "cid-1", &expected).unwrap());
    }

    #[tokio::test]
    async fn wire_probe_fails_fast_when_loopback_port_is_closed() {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let config = DnsConfig {
            bind_ip: "127.0.0.1".into(),
            port,
            ..DnsConfig::default()
        };
        let started = std::time::Instant::now();
        let result = probe_wire(&config).await;
        assert!(result.is_err());
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "expected fast ECONNREFUSED failure, took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn preflight_detects_foreign_tcp_and_udp_conflicts() {
        let tcp = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let tcp_port = tcp.local_addr().unwrap().port();
        let tcp_endpoint = Endpoint {
            role: "port",
            ip: Ipv4Addr::LOCALHOST,
            port: tcp_port,
            transport: "TCP",
        };
        let tcp_inodes = listener_inodes(tcp_endpoint).unwrap();
        assert_eq!(tcp_inodes.len(), 1);
        check_endpoint(tcp_endpoint, &tcp_inodes).unwrap();
        assert!(check_endpoint(tcp_endpoint, &HashSet::new()).is_err());

        let udp = std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let udp_port = udp.local_addr().unwrap().port();
        let udp_endpoint = Endpoint {
            role: "port",
            ip: Ipv4Addr::LOCALHOST,
            port: udp_port,
            transport: "UDP",
        };
        let udp_inodes = listener_inodes(udp_endpoint).unwrap();
        assert_eq!(udp_inodes.len(), 1);
        check_endpoint(udp_endpoint, &udp_inodes).unwrap();
        assert!(check_endpoint(udp_endpoint, &HashSet::new()).is_err());
    }
}
