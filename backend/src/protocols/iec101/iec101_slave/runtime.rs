use super::config::{Channel, Iec101Config};
use crate::docker::{container_id, matches, owned, running};
use crate::model::ProtocolConfig;
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::{
    collections::HashSet,
    net::{Ipv4Addr, Ipv6Addr},
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub fn service_args(
    config: &Iec101Config,
    immutable_image: String,
    args: &mut Vec<String>,
) -> Result<()> {
    args.extend([
        immutable_image,
        "--config-json".into(),
        serde_json::to_string(config)?,
    ]);
    Ok(())
}

pub fn has_required_labels(value: &Value) -> bool {
    let labels = &value["Config"]["Labels"];
    labels["io.protocol-target-lab.iec101-response-schema"] == "1"
        && labels["io.protocol-target-lab.iec101-client-schema"] == "1"
        && labels["io.protocol-target-lab.iec101-dual-schema"] == "1"
}

pub fn matches_resource(_: &Iec101Config, value: &Value) -> bool {
    value["HostConfig"]["NetworkMode"] == "host"
        && ["", "private"].contains(&value["HostConfig"]["PidMode"].as_str().unwrap_or("invalid"))
        && value["HostConfig"]["Privileged"] == false
        && value["Mounts"].as_array().is_some_and(|m| m.is_empty())
        && (value["HostConfig"]["Devices"].is_null()
            || value["HostConfig"]["Devices"]
                .as_array()
                .is_some_and(|m| m.is_empty()))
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

fn fixed(control: u8, address: u16, width: usize) -> Vec<u8> {
    let mut v = vec![0x10, control];
    v.extend_from_slice(&address.to_le_bytes()[..width]);
    let cs = v[1..].iter().fold(0u8, |s, b| s.wrapping_add(*b));
    v.extend_from_slice(&[cs, 0x16]);
    v
}

fn check_frame(v: &[u8], address: u16, width: usize) -> Result<(Option<u8>, Vec<u8>)> {
    if v == [0xe5] {
        return Ok((None, vec![]));
    }
    let body = if v.first() == Some(&0x10) && v.len() == 4 + width {
        &v[1..v.len() - 2]
    } else if v.len() >= 6
        && v[0] == 0x68
        && v[1] == v[2]
        && v[3] == 0x68
        && v.len() == v[1] as usize + 6
    {
        &v[4..v.len() - 2]
    } else {
        bail!("IEC 101 invalid native FT1.2 response shape");
    };
    if body.len() < 1 + width
        || v[v.len() - 1] != 0x16
        || body.iter().fold(0u8, |s, b| s.wrapping_add(*b)) != v[v.len() - 2]
    {
        bail!("IEC 101 invalid native FT1.2 checksum/length/end");
    }
    let la = if width == 1 {
        body[1] as u16
    } else {
        u16::from_le_bytes([body[1], body[2]])
    };
    if la != address || body[0] & 0x40 != 0 || body[0] & 0x10 != 0 {
        bail!("IEC 101 native reply address/secondary control or DFC mismatch");
    }
    Ok((Some(body[0] & 15), body[1 + width..].to_vec()))
}

async fn receive(s: &mut tokio::net::TcpStream, width: usize) -> Result<Vec<u8>> {
    let mut v = vec![0; 1];
    s.read_exact(&mut v).await?;
    match v[0] {
        0xe5 => {}
        0x10 => {
            v.resize(4 + width, 0);
            s.read_exact(&mut v[1..]).await?;
        }
        0x68 => {
            v.resize(4, 0);
            s.read_exact(&mut v[1..]).await?;
            let n = v[1] as usize + 6;
            if !(6..=261).contains(&n) {
                bail!("IEC 101 response frame size invalid");
            }
            v.resize(n, 0);
            s.read_exact(&mut v[4..]).await?;
        }
        _ => bail!("IEC 101 unexpected native response prefix"),
    }
    Ok(v)
}

fn little(b: &[u8]) -> u32 {
    b.iter()
        .enumerate()
        .fold(0, |n, (i, v)| n | ((*v as u32) << (8 * i)))
}

async fn channel_probe(host: &str, c: &Channel, double: bool) -> Result<()> {
    let width = if double { 2 } else { 1 };
    let mut s = tokio::net::TcpStream::connect((host, c.port)).await?;
    s.write_all(&fixed(0x40, c.link_address, width)).await?;
    let ack = receive(&mut s, width).await?;
    let (fc, p) = check_frame(&ack, c.link_address, width)?;
    if !p.is_empty() || (fc != Some(0) && !(fc.is_none() && c.single_char_ack)) {
        bail!("IEC 101 reset did not return native ACK");
    }
    s.write_all(&fixed(0x49, c.link_address, width)).await?;
    let (fc, p) = check_frame(&receive(&mut s, width).await?, c.link_address, width)?;
    if fc != Some(11) || !p.is_empty() {
        bail!("IEC 101 status did not return secondary FC11");
    }
    s.write_all(&fixed(0x7b, c.link_address, width)).await?;
    let (fc, a) = check_frame(&receive(&mut s, width).await?, c.link_address, width)?;
    let cot = if double { 2 } else { 1 };
    let ca = width;
    let ioa = if double { 3 } else { 1 };
    let hdr = 2 + cot + ca;
    if fc != Some(8) || a.len() != hdr + ioa + 1 || a[0] != 1 || a[1] != 1 || a[2] != 3 {
        bail!("IEC 101 class2 lacks actual startup single-point ASDU/COT3");
    }
    if (double && a[3] != c.originator_address)
        || little(&a[2 + cot..hdr]) != c.common_address as u32
        || little(&a[hdr..hdr + ioa]) != c.point.ioa
        || a[hdr + ioa] != u8::from(c.point.value)
    {
        bail!("IEC 101 actual ASDU address/width/value/quality mismatch");
    }
    s.shutdown().await?;
    let mut extra = [0u8; 1];
    if s.read(&mut extra).await? != 0 {
        bail!("IEC 101 unsolicited response after health requests");
    }
    Ok(())
}

async fn probe_wire(config: &Iec101Config) -> Result<()> {
    let host = config.probe_ip();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    tokio::time::timeout_at(deadline, async {
        tokio::try_join!(
            channel_probe(host, &config.single, false),
            channel_probe(host, &config.double, true)
        )?;
        Result::<()>::Ok(())
    })
    .await
    .map_err(|_| {
        anyhow::anyhow!("IEC 101 dual-channel readiness exceeded absolute 3-second deadline")
    })??;
    if tokio::time::Instant::now() >= deadline {
        bail!("IEC 101 dual-channel readiness exceeded absolute 3-second deadline");
    }
    Ok(())
}

pub async fn probe(
    config: &Iec101Config,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    // Check container liveness and boundaries FIRST so a crashed or replaced
    // worker fails fast rather than waiting on protocol handshakes.
    let expected = ProtocolConfig::Iec101(config.clone());
    let before = owned(deployment, Some(instance)).await?;
    if !probe_target_valid(&before, source_id, &expected)? {
        bail!("IEC 101 readiness target is not running or changed");
    }
    probe_wire(config).await?;
    let after = owned(deployment, Some(instance)).await?;
    if !probe_target_valid(&after, source_id, &expected)?
        || before[0]["State"]["Pid"] != after[0]["State"]["Pid"]
        || before[0]["State"]["StartedAt"] != after[0]["State"]["StartedAt"]
    {
        bail!("IEC 101 readiness target changed during observation");
    }
    Ok(())
}

fn overlaps(a: Ipv4Addr, b: Ipv4Addr) -> bool {
    a == b || a.is_unspecified() || b.is_unspecified()
}

fn proc_ip(value: &str, ipv6: bool) -> Result<Option<Ipv4Addr>> {
    if !ipv6 {
        if value.len() != 8 {
            bail!("invalid IPv4 socket table address");
        }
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

fn read_tcp_table(path: &str) -> Result<String> {
    match std::fs::read_to_string(path) {
        Ok(contents) => Ok(contents),
        Err(e) if path == "/proc/net/tcp6" && e.kind() == std::io::ErrorKind::NotFound => {
            Ok(String::new())
        }
        Err(e) => Err(e).with_context(|| format!("cannot inspect TCP listeners: {path}")),
    }
}

fn listener_inodes(ip: Ipv4Addr, port: u16) -> Result<HashSet<u64>> {
    let mut inodes = HashSet::new();
    for (path, ipv6) in [("/proc/net/tcp", false), ("/proc/net/tcp6", true)] {
        let text = read_tcp_table(path)?;
        for line in text.lines().skip(1) {
            let fields = line.split_whitespace().collect::<Vec<_>>();
            if fields.len() < 10 || fields[3] != "0A" {
                continue;
            }
            let Some((raw_ip, raw_port)) = fields[1].split_once(':') else {
                continue;
            };
            if u16::from_str_radix(raw_port, 16)? != port {
                continue;
            }
            if proc_ip(raw_ip, ipv6)?.is_some_and(|bound| overlaps(bound, ip)) {
                inodes.insert(fields[9].parse()?);
            }
        }
    }
    Ok(inodes)
}

async fn owned_socket_inodes(id: &str, config: &Iec101Config) -> Result<HashSet<u64>> {
    let before: Vec<Value> = serde_json::from_str(&crate::docker::cmd(&["inspect", id]).await?)?;
    let before = before.first().context("missing existing IEC 101 worker")?;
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
        bail!("existing IEC 101 worker has unexpected network, process or configuration ownership");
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
    let after = after
        .first()
        .context("existing IEC 101 worker disappeared")?;
    if !running(after)
        || before["State"]["Pid"] != after["State"]["Pid"]
        || before["State"]["StartedAt"] != after["State"]["StartedAt"]
        || before["Id"] != after["Id"]
    {
        bail!("existing IEC 101 worker changed during socket inspection");
    }
    Ok(sockets)
}

fn check_endpoint(name: &str, ip: Ipv4Addr, port: u16, own_sockets: &HashSet<u64>) -> Result<()> {
    let listeners = listener_inodes(ip, port)?;
    let foreign = listeners.difference(own_sockets).next().is_some();
    let has_owned = listeners.intersection(own_sockets).next().is_some();
    if foreign {
        bail!("config.{name}.port: another TCP listener conflicts with {ip}:{port}");
    }
    if has_owned {
        return Ok(());
    }
    std::net::TcpListener::bind((ip, port))
        .map(drop)
        .with_context(|| format!("config.{name}.port: TCP {ip}:{port} is unavailable"))?;
    Ok(())
}

pub async fn preflight(
    config: &Iec101Config,
    own: Option<&Iec101Config>,
    own_id: Option<&str>,
) -> Result<()> {
    let ip: Ipv4Addr = config
        .bind_ip
        .parse()
        .context("config.bind_ip: expected IPv4 address")?;
    let address_check = std::net::TcpListener::bind((ip, 0))
        .context("config.bind_ip: address is not available on this host")?;
    drop(address_check);
    let own_sockets = if let (Some(old), Some(id)) = (own, own_id) {
        owned_socket_inodes(id, old)
            .await
            .context("could not identify existing IEC 101 sockets before restart")?
    } else {
        HashSet::new()
    };
    check_endpoint("single", ip, config.single.port, &own_sockets)?;
    check_endpoint("double", ip, config.double.port, &own_sockets)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resource_matching_requires_host_network_private_pid_unprivileged_no_mounts_and_labels() {
        let config = Iec101Config::default();
        let valid = json!({
            "HostConfig": {
                "NetworkMode": "host",
                "PidMode": "",
                "Privileged": false,
                "Devices": []
            },
            "Mounts": [],
            "Config": {
                "Labels": {
                    "io.protocol-target-lab.iec101-response-schema": "1",
                    "io.protocol-target-lab.iec101-client-schema": "1",
                    "io.protocol-target-lab.iec101-dual-schema": "1"
                }
            }
        });
        assert!(matches_resource(&config, &valid));

        let mut pid_private = valid.clone();
        pid_private["HostConfig"]["PidMode"] = json!("private");
        pid_private["HostConfig"]["Devices"] = Value::Null;
        assert!(matches_resource(&config, &pid_private));

        for (key, value) in [
            ("NetworkMode", json!("bridge")),
            ("PidMode", json!("host")),
            ("PidMode", json!("container:other")),
            ("Privileged", json!(true)),
            ("Devices", json!([{"PathOnHost": "/dev/ttyS0"}])),
        ] {
            let mut bad = valid.clone();
            bad["HostConfig"][key] = value.clone();
            assert!(!matches_resource(&config, &bad), "{key}={value}");
        }

        let mut with_mount = valid.clone();
        with_mount["Mounts"] = json!([{"Source": "/tmp", "Destination": "/tmp"}]);
        assert!(!matches_resource(&config, &with_mount));

        for label in [
            "io.protocol-target-lab.iec101-response-schema",
            "io.protocol-target-lab.iec101-client-schema",
            "io.protocol-target-lab.iec101-dual-schema",
        ] {
            let mut bad = valid.clone();
            bad["Config"]["Labels"][label] = json!("wrong");
            assert!(!matches_resource(&config, &bad), "{label}");
        }
    }

    #[test]
    fn probe_target_validation_rejects_stopped_or_replaced_container() {
        let config = Iec101Config::default();
        let expected = ProtocolConfig::from(config);
        let valid = json!({
            "Id": "cid-1",
            "State": {"Running": true},
            "HostConfig": {
                "NetworkMode": "host",
                "PidMode": "",
                "Privileged": false,
                "Devices": []
            },
            "Mounts": [],
            "Config": {
                "Labels": {
                    (crate::docker::HASH): expected.fingerprint(),
                    "io.protocol-target-lab.iec101-response-schema": "1",
                    "io.protocol-target-lab.iec101-client-schema": "1",
                    "io.protocol-target-lab.iec101-dual-schema": "1"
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

    #[test]
    fn fixed_reference_vectors_and_proc_addresses_are_exact() {
        assert_eq!(fixed(0x40, 1, 1), [0x10, 0x40, 1, 0x41, 0x16]);
        assert_eq!(fixed(0x7b, 4660, 2), [0x10, 0x7b, 0x34, 0x12, 0xc1, 0x16]);
        assert_eq!(check_frame(&[0xe5], 1, 1).unwrap().0, None);
        assert_eq!(
            proc_ip("0100007F", false).unwrap(),
            Some(Ipv4Addr::LOCALHOST)
        );
        assert_eq!(
            proc_ip("0000000000000000FFFF00000100007F", true).unwrap(),
            Some(Ipv4Addr::LOCALHOST)
        );
        assert_eq!(
            proc_ip("00000000000000000000000000000000", true).unwrap(),
            Some(Ipv4Addr::UNSPECIFIED)
        );
    }

    #[test]
    fn ipv6_disabled_hosts_can_inspect_tcp_without_hiding_other_io_errors() {
        let table = read_tcp_table("/proc/net/tcp6").unwrap();
        if !std::path::Path::new("/proc/net/tcp6").exists() {
            assert!(table.is_empty());
        }
        assert!(read_tcp_table("/proc/net/protocol-target-lab-nonexistent-table").is_err());
    }

    #[tokio::test]
    async fn wire_probe_fails_fast_when_loopback_ports_are_closed() {
        let l1 = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let l2 = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let p1 = l1.local_addr().unwrap().port();
        let p2 = l2.local_addr().unwrap().port();
        drop(l1);
        drop(l2);
        let mut config = Iec101Config {
            bind_ip: "127.0.0.1".into(),
            ..Iec101Config::default()
        };
        config.single.port = p1;
        config.double.port = p2;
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
    fn preflight_detects_foreign_tcp_conflicts() {
        let tcp = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let tcp_port = tcp.local_addr().unwrap().port();
        let tcp_inodes = listener_inodes(Ipv4Addr::LOCALHOST, tcp_port).unwrap();
        assert_eq!(tcp_inodes.len(), 1);
        check_endpoint("single", Ipv4Addr::LOCALHOST, tcp_port, &tcp_inodes).unwrap();
        assert!(check_endpoint("single", Ipv4Addr::LOCALHOST, tcp_port, &HashSet::new()).is_err());
    }
}
