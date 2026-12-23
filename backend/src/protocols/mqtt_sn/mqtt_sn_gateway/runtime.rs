use super::config::{Endpoint, MqttSnConfig};
use anyhow::{Context, Result, bail};
use serde_json::Value;
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    collections::HashSet,
    net::{Ipv4Addr, Ipv6Addr, SocketAddrV4},
    time::Duration,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub fn service_args(
    config: &MqttSnConfig,
    immutable_image: String,
    args: &mut Vec<String>,
) -> Result<()> {
    args.extend([
        "--ipc".into(),
        "private".into(),
        immutable_image,
        "--config-json".into(),
        serde_json::to_string(config)?,
    ]);
    Ok(())
}

pub fn has_required_labels(value: &Value) -> bool {
    let labels = &value["Config"]["Labels"];
    labels["io.protocol-target-lab.mqtt-sn-response-schema"] == "1"
        && labels["io.protocol-target-lab.mqtt-sn-client-schema"] == "1"
        && labels["io.protocol-target-lab.mqtt-sn-register-capacity"] == "bounded-v1"
        && labels["io.protocol-target-lab.paho-mqtt-sn-version"] == "1.5.1"
        && labels["io.protocol-target-lab.mqtt-sn-broker-packet-size"] == "full-v1"
}

pub fn matches_resource(_: &MqttSnConfig, value: &Value) -> bool {
    value["HostConfig"]["NetworkMode"] == "host"
        && value["HostConfig"]["IpcMode"] == "private"
        && ["", "private"].contains(&value["HostConfig"]["PidMode"].as_str().unwrap_or("invalid"))
        && has_required_labels(value)
}

fn socket(ip: Ipv4Addr, port: u16, shared: bool) -> Result<std::net::UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(shared)?;
    socket.bind(&SocketAddrV4::new(ip, port).into())?;
    Ok(socket.into())
}

fn route_source(group: Ipv4Addr, port: u16) -> Result<Ipv4Addr> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    // UDP connect chooses a local route without sending a packet.
    socket
        .connect((group, port))
        .context("config.discovery_group: no multicast route")?;
    match socket.local_addr()?.ip() {
        std::net::IpAddr::V4(ip) if !ip.is_unspecified() => Ok(ip),
        _ => bail!("config.discovery_group: no IPv4 multicast source address"),
    }
}

fn receiver(group: Ipv4Addr, port: u16) -> Result<std::net::UdpSocket> {
    // Linux group-address binding also filters destination, rather than accepting
    // unrelated groups that share this discovery port.
    let socket = socket(group, port, true)?;
    socket.join_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED)?;
    socket.set_nonblocking(true)?;
    Ok(socket)
}

async fn mqtt_packet(socket: &mut tokio::net::TcpStream) -> Result<(u8, Vec<u8>)> {
    let kind = socket.read_u8().await?;
    let (mut length, mut multiplier) = (0usize, 1usize);
    for _ in 0..4 {
        let byte = socket.read_u8().await?;
        length += (byte as usize & 127) * multiplier;
        if length > 4096 {
            bail!("MQTT private broker readiness response exceeds 4096 bytes");
        }
        if byte & 128 == 0 {
            let mut body = vec![0; length];
            socket.read_exact(&mut body).await?;
            return Ok((kind, body));
        }
        multiplier *= 128;
    }
    bail!("MQTT private broker invalid remaining length")
}

async fn probe_private_broker(host: &str, port: u16) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(2), async {
        let mut socket = tokio::net::TcpStream::connect((host, port)).await?;
        let id = format!(
            "plab-h-{}",
            &uuid::Uuid::new_v4().simple().to_string()[..12]
        );
        let mut connect = vec![0, 4, b'M', b'Q', b'T', b'T', 4, 2, 0, 10];
        connect.extend_from_slice(&(id.len() as u16).to_be_bytes());
        connect.extend_from_slice(id.as_bytes());
        let mut wire = vec![0x10, connect.len() as u8];
        wire.extend(connect);
        socket.write_all(&wire).await?;
        let (kind, body) = mqtt_packet(&mut socket).await?;
        if kind != 0x20 || body != [0, 0] {
            bail!("private MQTT broker CONNECT did not receive a clean-session CONNACK");
        }
        socket.write_all(&[0xc0, 0]).await?;
        let (kind, body) = mqtt_packet(&mut socket).await?;
        if kind != 0xd0 || !body.is_empty() {
            bail!("private MQTT broker PING did not receive PINGRESP");
        }
        socket.write_all(&[0xe0, 0]).await?;
        let mut end = [0];
        if socket.read(&mut end).await? != 0 {
            bail!("private MQTT broker unexpected data after DISCONNECT");
        }
        Ok::<_, anyhow::Error>(())
    })
    .await
    .context("private MQTT broker readiness timed out")?
}

fn probe_target_valid(
    resources: &[Value],
    source_id: &str,
    expected: &crate::model::ProtocolConfig,
) -> Result<bool> {
    let [container] = resources else {
        return Ok(false);
    };
    Ok(crate::docker::container_id(container)? == source_id
        && crate::docker::running(container)
        && crate::docker::matches(container, expected))
}

async fn probe_discovery(config: &MqttSnConfig) -> Result<()> {
    let group: Ipv4Addr = config.discovery_group.parse()?;
    let source = route_source(group, config.discovery_port)?;
    let socket = tokio::net::UdpSocket::from_std(receiver(group, config.discovery_port)?)?;
    let mut data = [0; 2048];
    for _ in 0..32 {
        match socket.try_recv_from(&mut data) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(e) => return Err(e.into()),
        }
    }
    let request = tokio::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
    let retry_interval = Duration::from_millis(250);
    let mut next_send = tokio::time::Instant::now();
    let mut received = 0usize;
    while received < 64 {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            bail!("MQTT-SN discovery timed out waiting for matching multicast GWINFO");
        }
        if now >= next_send {
            request
                .send_to(&[3, 1, 0], (Ipv4Addr::LOCALHOST, config.port))
                .await?;
            next_send = now + retry_interval;
        }
        let wait_until = std::cmp::min(deadline, next_send);
        match tokio::time::timeout_at(wait_until, socket.recv_from(&mut data)).await {
            Ok(Ok((size, peer))) => {
                received += 1;
                if size == 3
                    && data[..3] == [3, 2, config.gateway_id as u8]
                    && peer.port() == config.port
                    && [
                        std::net::IpAddr::V4(source),
                        std::net::IpAddr::V4(Ipv4Addr::LOCALHOST),
                    ]
                    .contains(&peer.ip())
                {
                    return Ok(());
                }
            }
            Ok(Err(error)) => return Err(error.into()),
            Err(_) => {}
        }
    }
    bail!("MQTT-SN discovery exceeded datagram budget without matching GWINFO")
}

pub async fn probe(
    config: &MqttSnConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(3), async {
        // Verify container liveness and private loopback TCP broker FIRST so an unready
        // or crashed worker fails fast (<1ms ECONNREFUSED) instead of stalling on UDP.
        let expected: crate::model::ProtocolConfig = config.clone().into();
        let resources = crate::docker::owned(deployment, Some(instance)).await?;
        if !probe_target_valid(&resources, source_id, &expected)? {
            bail!("MQTT-SN readiness target is not running or changed");
        }
        probe_private_broker(&config.broker_host, config.broker_port).await?;
        probe_discovery(config).await?;
        Ok::<_, anyhow::Error>(())
    })
    .await
    .context("MQTT-SN gateway/private broker readiness timed out")?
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

async fn owned_socket_inodes(id: &str, config: &MqttSnConfig) -> Result<HashSet<u64>> {
    let before: Vec<Value> = serde_json::from_str(&crate::docker::cmd(&["inspect", id]).await?)?;
    let before = before.first().context("missing existing MQTT-SN worker")?;
    let expected: crate::model::ProtocolConfig = config.clone().into();
    if !crate::docker::running(before)
        || !crate::docker::matches(before, &expected)
        || before["HostConfig"]["NetworkMode"] != "host"
        || !["", "private"].contains(
            &before["HostConfig"]["PidMode"]
                .as_str()
                .unwrap_or("invalid"),
        )
    {
        bail!("existing MQTT-SN worker has unexpected network/process/configuration ownership");
    }
    // Read the private PID namespace as the worker's normal user. This includes
    // the supervisor's native children without requiring host /proc privileges.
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
        .context("existing MQTT-SN worker disappeared")?;
    if !crate::docker::running(after)
        || before["State"]["Pid"] != after["State"]["Pid"]
        || before["State"]["StartedAt"] != after["State"]["StartedAt"]
        || before["Id"] != after["Id"]
    {
        bail!("existing MQTT-SN worker changed during socket inspection");
    }
    Ok(sockets)
}

fn check_endpoint(endpoint: Endpoint, own_sockets: &HashSet<u64>) -> Result<()> {
    let listeners = listener_inodes(endpoint)?;
    let foreign = listeners.difference(own_sockets).next().is_some();
    let has_owned = listeners.intersection(own_sockets).next().is_some();
    if foreign && !endpoint.shared {
        bail!(
            "config.{}: another {} listener conflicts with {}:{}",
            endpoint.role,
            endpoint.transport,
            endpoint.ip,
            endpoint.port
        );
    }
    if !foreign && has_owned {
        return Ok(());
    }
    let result = if endpoint.transport == "TCP" {
        std::net::TcpListener::bind((endpoint.ip, endpoint.port)).map(drop)
    } else {
        socket(endpoint.ip, endpoint.port, endpoint.shared)
            .map(drop)
            .map_err(|e| std::io::Error::other(e.to_string()))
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
    config: &MqttSnConfig,
    own: Option<&MqttSnConfig>,
    own_id: Option<&str>,
) -> Result<()> {
    let own_sockets = if let (Some(old), Some(id)) = (own, own_id) {
        owned_socket_inodes(id, old)
            .await
            .context("could not identify existing MQTT-SN sockets before restart")?
    } else {
        HashSet::new()
    };
    for endpoint in config.endpoints() {
        check_endpoint(endpoint, &own_sockets)?;
    }
    let group: Ipv4Addr = config.discovery_group.parse()?;
    route_source(group, config.discovery_port)?;
    // Check membership/routing before removing the old gateway, on an ephemeral
    // receiver so a legitimate endpoint-role change is not blocked by its sockets.
    drop(
        receiver(group, 0)
            .context("config.discovery_group: multicast membership is unavailable")?,
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resource_matching_requires_host_network_private_ipc_pid_and_labels() {
        let config = MqttSnConfig::default();
        let valid = json!({
            "HostConfig": {
                "NetworkMode": "host",
                "IpcMode": "private",
                "PidMode": ""
            },
            "Config": {
                "Labels": {
                    "io.protocol-target-lab.mqtt-sn-response-schema": "1",
                    "io.protocol-target-lab.mqtt-sn-client-schema": "1",
                    "io.protocol-target-lab.mqtt-sn-register-capacity": "bounded-v1",
                    "io.protocol-target-lab.paho-mqtt-sn-version": "1.5.1",
                    "io.protocol-target-lab.mqtt-sn-broker-packet-size": "full-v1"
                }
            }
        });
        assert!(matches_resource(&config, &valid));

        let mut pid_private = valid.clone();
        pid_private["HostConfig"]["PidMode"] = json!("private");
        assert!(matches_resource(&config, &pid_private));

        for (key, value) in [
            ("NetworkMode", "bridge"),
            ("IpcMode", "host"),
            ("PidMode", "host"),
        ] {
            let mut bad = valid.clone();
            bad["HostConfig"][key] = json!(value);
            assert!(!matches_resource(&config, &bad), "{key}={value}");
        }

        for label in [
            "io.protocol-target-lab.mqtt-sn-response-schema",
            "io.protocol-target-lab.mqtt-sn-client-schema",
            "io.protocol-target-lab.mqtt-sn-register-capacity",
            "io.protocol-target-lab.paho-mqtt-sn-version",
            "io.protocol-target-lab.mqtt-sn-broker-packet-size",
        ] {
            let mut bad = valid.clone();
            bad["Config"]["Labels"][label] = json!("wrong");
            assert!(!matches_resource(&config, &bad), "{label}");
        }
    }

    #[test]
    fn shared_discovery_does_not_exempt_a_foreign_listener_when_becoming_primary() {
        let owned = socket(Ipv4Addr::UNSPECIFIED, 0, true).unwrap();
        let endpoint = Endpoint {
            role: "discovery",
            ip: Ipv4Addr::UNSPECIFIED,
            port: owned.local_addr().unwrap().port(),
            transport: "UDP",
            shared: true,
        };
        let owned_inodes = listener_inodes(endpoint).unwrap();
        assert_eq!(owned_inodes.len(), 1);
        check_endpoint(
            Endpoint {
                role: "gateway",
                shared: false,
                ..endpoint
            },
            &owned_inodes,
        )
        .unwrap();
        let foreign = socket(Ipv4Addr::UNSPECIFIED, endpoint.port, true).unwrap();
        assert_eq!(listener_inodes(endpoint).unwrap().len(), 2);
        check_endpoint(endpoint, &owned_inodes).unwrap();
        let error = check_endpoint(
            Endpoint {
                role: "gateway",
                shared: false,
                ..endpoint
            },
            &owned_inodes,
        )
        .unwrap_err();
        assert!(error.to_string().contains("another UDP listener"));
        drop(foreign);
        drop(owned);
    }

    #[test]
    fn linux_socket_addresses_include_ipv4_mapped_and_dual_stack_conflicts() {
        assert_eq!(
            proc_ip("0100007F", false).unwrap(),
            Some(Ipv4Addr::LOCALHOST)
        );
        assert_eq!(
            proc_ip("00000000000000000000000000000000", true).unwrap(),
            Some(Ipv4Addr::UNSPECIFIED)
        );
        assert_eq!(
            proc_ip("0000000000000000FFFF00000100007F", true).unwrap(),
            Some(Ipv4Addr::LOCALHOST)
        );
        assert_eq!(
            proc_ip("00000000000000000000000001000000", true).unwrap(),
            None
        );
    }

    #[test]
    fn probe_target_validation_rejects_stopped_or_replaced_container() {
        let config = MqttSnConfig::default();
        let expected: crate::model::ProtocolConfig = config.into();
        let valid = json!({
            "Id": "cid-1",
            "State": {"Running": true},
            "HostConfig": {
                "NetworkMode": "host",
                "IpcMode": "private",
                "PidMode": ""
            },
            "Config": {
                "Labels": {
                    (crate::docker::HASH): expected.fingerprint(),
                    "io.protocol-target-lab.mqtt-sn-response-schema": "1",
                    "io.protocol-target-lab.mqtt-sn-client-schema": "1",
                    "io.protocol-target-lab.mqtt-sn-register-capacity": "bounded-v1",
                    "io.protocol-target-lab.paho-mqtt-sn-version": "1.5.1",
                    "io.protocol-target-lab.mqtt-sn-broker-packet-size": "full-v1"
                }
            }
        });
        assert!(probe_target_valid(std::slice::from_ref(&valid), "cid-1", &expected).unwrap());
        assert!(!probe_target_valid(&[], "cid-1", &expected).unwrap());
        assert!(!probe_target_valid(std::slice::from_ref(&valid), "cid-2", &expected).unwrap());
        let mut stopped = valid.clone();
        stopped["State"]["Running"] = json!(false);
        assert!(!probe_target_valid(&[stopped], "cid-1", &expected).unwrap());
        assert!(!probe_target_valid(&[valid.clone(), valid], "cid-1", &expected).unwrap());
    }

    #[tokio::test]
    async fn private_broker_probe_fails_fast_when_loopback_port_is_closed() {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let started = std::time::Instant::now();
        let result = probe_private_broker("127.0.0.1", port).await;
        assert!(result.is_err());
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "expected fast ECONNREFUSED failure, took {:?}",
            started.elapsed()
        );
    }
}
