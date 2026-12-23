use super::config::{Iec104Config, SinglePoint};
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
    config: &Iec104Config,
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
    labels["io.protocol-target-lab.iec104-response-schema"] == "1"
        && labels["io.protocol-target-lab.iec104-client-schema"] == "1"
        && labels["io.protocol-target-lab.iec104-stream-framing"] == "incremental-v1"
        && labels["io.protocol-target-lab.c104-patches"] == "cs104-incremental-length-read-v1"
        && labels["io.protocol-target-lab.c104-version"] == "2.2.1"
}

pub fn matches_resource(_: &Iec104Config, value: &Value) -> bool {
    value["HostConfig"]["NetworkMode"] == "host"
        && ["", "private"].contains(&value["HostConfig"]["PidMode"].as_str().unwrap_or("invalid"))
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

enum Frame {
    Information(Vec<u8>),
    Supervisory,
    Unnumbered(u8),
}

struct Link {
    socket: tokio::net::TcpStream,
    sent: u16,
    received: u16,
    frames: usize,
    bytes: usize,
}

impl Link {
    async fn u(&mut self, command: u8) -> Result<()> {
        self.socket.write_all(&[0x68, 4, command, 0, 0, 0]).await?;
        Ok(())
    }

    async fn frame(&mut self) -> Result<Frame> {
        self.frames += 1;
        if self.frames > 32 {
            bail!("IEC104 readiness exceeded frame budget");
        }
        let mut header = [0; 2];
        self.socket.read_exact(&mut header).await?;
        if header[0] != 0x68 || !(4..=253).contains(&header[1]) {
            bail!("IEC104 invalid APDU header");
        }
        self.bytes += usize::from(header[1]) + 2;
        if self.bytes > 8192 {
            bail!("IEC104 readiness exceeded wire budget");
        }
        let mut data = vec![0; usize::from(header[1])];
        self.socket.read_exact(&mut data).await?;
        if data[0] & 1 == 0 {
            if data.len() < 10 || data[2] & 1 != 0 {
                bail!("IEC104 invalid information frame");
            }
            let ns = u16::from_le_bytes([data[0], data[1]]) >> 1;
            let nr = u16::from_le_bytes([data[2], data[3]]) >> 1;
            if ns != self.received || nr > self.sent {
                bail!("IEC104 unexpected sequence or acknowledgement");
            }
            self.received = (self.received + 1) & 0x7fff;
            let ack = (self.received << 1).to_le_bytes();
            self.socket
                .write_all(&[0x68, 4, 1, 0, ack[0], ack[1]])
                .await?;
            Ok(Frame::Information(data.split_off(4)))
        } else if data[0] == 1 {
            if data.len() != 4
                || data[1] != 0
                || data[2] & 1 != 0
                || (u16::from_le_bytes([data[2], data[3]]) >> 1) > self.sent
            {
                bail!("IEC104 invalid supervisory acknowledgement");
            }
            Ok(Frame::Supervisory)
        } else {
            if data.len() != 4
                || data[1..] != [0, 0, 0]
                || ![7, 11, 19, 35, 67, 131].contains(&data[0])
            {
                bail!("IEC104 invalid U frame");
            }
            Ok(Frame::Unnumbered(data[0]))
        }
    }

    async fn expect_u(&mut self, command: u8) -> Result<()> {
        loop {
            match self.frame().await? {
                Frame::Unnumbered(v) if v == command => return Ok(()),
                Frame::Unnumbered(67) => self.u(131).await?,
                Frame::Unnumbered(_) => bail!("IEC104 unexpected U response"),
                Frame::Information(_) | Frame::Supervisory => {}
            }
        }
    }

    async fn read_single(&mut self, point: &SinglePoint) -> Result<()> {
        let ca = point.ca.to_le_bytes();
        let ioa = point.ioa.to_le_bytes();
        let tx = (self.sent << 1).to_le_bytes();
        let rx = (self.received << 1).to_le_bytes();
        self.socket
            .write_all(&[
                0x68, 13, tx[0], tx[1], rx[0], rx[1], 102, 1, 5, 0, ca[0], ca[1], ioa[0], ioa[1],
                ioa[2],
            ])
            .await?;
        self.sent += 1;
        loop {
            match self.frame().await? {
                Frame::Information(asdu) => {
                    if asdu.len() == 10
                        && asdu[0] == 1
                        && asdu[1] & 127 == 1
                        && asdu[2] == 5
                        && asdu[3] == 0
                        && asdu[4..6] == ca
                        && asdu[6..9] == ioa[..3]
                        && asdu[9] & 0xfe == 0
                    {
                        return Ok(());
                    }
                    if asdu.len() >= 6 && asdu[4..6] == ca && asdu[2] & 0x3f >= 44 {
                        bail!("IEC104 read was rejected");
                    }
                }
                Frame::Supervisory => {}
                Frame::Unnumbered(67) => self.u(131).await?,
                Frame::Unnumbered(_) => bail!("IEC104 unexpected U response during read"),
            }
        }
    }
}

async fn probe_wire(config: &Iec104Config) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(4), async {
        let mut link = Link {
            socket: tokio::net::TcpStream::connect((config.probe_ip(), config.port)).await?,
            sent: 0,
            received: 0,
            frames: 0,
            bytes: 0,
        };
        link.u(7).await?;
        link.expect_u(11).await?;
        // Values are mutable runtime state. Verify actual typed ASDU/address, not the startup value.
        link.read_single(&config.points.single).await?;
        link.u(19).await?;
        link.expect_u(35).await?;
        link.socket.shutdown().await?;
        let mut closing = vec![];
        link.socket.take(257).read_to_end(&mut closing).await?;
        if closing.len() > 256 {
            bail!("IEC104 unexpected data after readiness close");
        }
        Ok::<_, anyhow::Error>(())
    })
    .await
    .context("IEC104 readiness timed out")?
}

pub async fn probe(
    config: &Iec104Config,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    // Check container liveness FIRST so a crashed or exited worker fails fast
    // rather than stalling repeated readiness attempts.
    let expected = ProtocolConfig::Iec104(config.clone());
    let before = owned(deployment, Some(instance)).await?;
    if !probe_target_valid(&before, source_id, &expected)? {
        bail!("IEC104 readiness target is not running or changed");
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

fn listener_inodes(ip: Ipv4Addr, port: u16) -> Result<HashSet<u64>> {
    let mut inodes = HashSet::new();
    for (path, ipv6) in [("/proc/net/tcp", false), ("/proc/net/tcp6", true)] {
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

async fn owned_socket_inodes(id: &str, config: &Iec104Config) -> Result<HashSet<u64>> {
    let before: Vec<Value> = serde_json::from_str(&crate::docker::cmd(&["inspect", id]).await?)?;
    let before = before.first().context("missing existing IEC104 worker")?;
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
        bail!("existing IEC104 worker has unexpected network, process or configuration ownership");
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
        .context("existing IEC104 worker disappeared")?;
    if !running(after)
        || before["State"]["Pid"] != after["State"]["Pid"]
        || before["State"]["StartedAt"] != after["State"]["StartedAt"]
        || before["Id"] != after["Id"]
    {
        bail!("existing IEC104 worker changed during socket inspection");
    }
    Ok(sockets)
}

fn check_endpoint(ip: Ipv4Addr, port: u16, own_sockets: &HashSet<u64>) -> Result<()> {
    let listeners = listener_inodes(ip, port)?;
    let foreign = listeners.difference(own_sockets).next().is_some();
    let has_owned = listeners.intersection(own_sockets).next().is_some();
    if foreign {
        bail!("config.port: another TCP listener conflicts with {ip}:{port}");
    }
    if has_owned {
        return Ok(());
    }
    std::net::TcpListener::bind((ip, port))
        .map(drop)
        .with_context(|| format!("config.port: TCP {ip}:{port} is unavailable"))?;
    Ok(())
}

pub async fn preflight(
    config: &Iec104Config,
    own: Option<&Iec104Config>,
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
            .context("could not identify existing IEC104 sockets before restart")?
    } else {
        HashSet::new()
    };
    check_endpoint(ip, config.port, &own_sockets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resource_matching_requires_host_network_private_pid_and_iec104_labels() {
        let config = Iec104Config::default();
        let valid = json!({
            "HostConfig": {
                "NetworkMode": "host",
                "PidMode": ""
            },
            "Config": {
                "Labels": {
                    "io.protocol-target-lab.iec104-response-schema": "1",
                    "io.protocol-target-lab.iec104-client-schema": "1",
                    "io.protocol-target-lab.iec104-stream-framing": "incremental-v1",
                    "io.protocol-target-lab.c104-patches": "cs104-incremental-length-read-v1",
                    "io.protocol-target-lab.c104-version": "2.2.1"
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
            "io.protocol-target-lab.iec104-response-schema",
            "io.protocol-target-lab.iec104-client-schema",
            "io.protocol-target-lab.iec104-stream-framing",
            "io.protocol-target-lab.c104-patches",
            "io.protocol-target-lab.c104-version",
        ] {
            let mut bad = valid.clone();
            bad["Config"]["Labels"][label] = json!("wrong");
            assert!(!matches_resource(&config, &bad), "{label}");
        }
    }

    #[test]
    fn probe_target_validation_rejects_stopped_or_replaced_container() {
        let config = Iec104Config::default();
        let expected = ProtocolConfig::from(config);
        let valid = json!({
            "Id": "cid-1",
            "State": {"Running": true},
            "HostConfig": {"NetworkMode": "host", "PidMode": ""},
            "Config": {
                "Labels": {
                    (crate::docker::HASH): expected.fingerprint(),
                    "io.protocol-target-lab.iec104-response-schema": "1",
                    "io.protocol-target-lab.iec104-client-schema": "1",
                    "io.protocol-target-lab.iec104-stream-framing": "incremental-v1",
                    "io.protocol-target-lab.c104-patches": "cs104-incremental-length-read-v1",
                    "io.protocol-target-lab.c104-version": "2.2.1"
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
        let config = Iec104Config {
            bind_ip: "127.0.0.1".into(),
            port,
            ..Iec104Config::default()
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
    fn preflight_detects_foreign_tcp_conflicts() {
        let tcp = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let tcp_port = tcp.local_addr().unwrap().port();
        let tcp_inodes = listener_inodes(Ipv4Addr::LOCALHOST, tcp_port).unwrap();
        assert_eq!(tcp_inodes.len(), 1);
        check_endpoint(Ipv4Addr::LOCALHOST, tcp_port, &tcp_inodes).unwrap();
        assert!(check_endpoint(Ipv4Addr::LOCALHOST, tcp_port, &HashSet::new()).is_err());
    }
}
