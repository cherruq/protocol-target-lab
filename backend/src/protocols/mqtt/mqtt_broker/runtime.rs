use super::config::MqttConfig;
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
    config: &MqttConfig,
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
    labels["io.protocol-target-lab.mqtt-response-schema"] == "1"
        && labels["io.protocol-target-lab.mqtt-packet-size"] == "full-v1"
        && labels["io.protocol-target-lab.mosquitto-patches"] == "full-packet-size-v1"
        && labels["io.protocol-target-lab.mqtt-client-schema"] == "1"
        && labels["io.protocol-target-lab.mosquitto-version"] == "2.0.18"
}

pub fn matches_resource(_: &MqttConfig, value: &Value) -> bool {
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

async fn packet(socket: &mut tokio::net::TcpStream) -> Result<(u8, Vec<u8>)> {
    let kind = socket.read_u8().await?;
    let (mut length, mut multiplier) = (0usize, 1usize);
    for _ in 0..4 {
        let byte = socket.read_u8().await?;
        length += (byte as usize & 127) * multiplier;
        if length > 4096 {
            bail!("MQTT readiness response exceeds 4096 bytes");
        }
        if byte & 128 == 0 {
            let mut body = vec![0; length];
            socket.read_exact(&mut body).await?;
            return Ok((kind, body));
        }
        multiplier *= 128;
    }
    bail!("MQTT invalid remaining length")
}

async fn probe_wire(config: &MqttConfig) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(2), async {
        let mut socket = tokio::net::TcpStream::connect((config.probe_ip(), config.port)).await?;
        let id = format!(
            "plab-h-{}",
            &uuid::Uuid::new_v4().simple().to_string()[..12]
        );
        let mut connect = vec![0, 4, b'M', b'Q', b'T', b'T', 4, 2, 0, 10];
        connect.extend_from_slice(&(id.len() as u16).to_be_bytes());
        connect.extend_from_slice(id.as_bytes());
        let remaining = u8::try_from(connect.len()).context("MQTT CONNECT length overflow")?;
        let mut wire = vec![0x10, remaining];
        wire.extend(connect);
        socket.write_all(&wire).await?;
        let (kind, body) = packet(&mut socket).await?;
        if kind != 0x20 || body != [0, 0] {
            bail!("MQTT CONNECT did not receive a successful clean-session CONNACK");
        }
        socket.write_all(&[0xc0, 0]).await?;
        let (kind, body) = packet(&mut socket).await?;
        if kind != 0xd0 || !body.is_empty() {
            bail!("MQTT PING did not receive PINGRESP");
        }
        socket.write_all(&[0xe0, 0]).await?;
        let mut end = [0];
        if socket.read(&mut end).await? != 0 {
            bail!("MQTT unexpected data after DISCONNECT");
        }
        Ok::<_, anyhow::Error>(())
    })
    .await
    .context("MQTT readiness timed out")?
}

pub async fn probe(
    config: &MqttConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    // Check container liveness FIRST so a crashed or exited worker fails fast
    // rather than stalling repeated readiness attempts.
    let expected = ProtocolConfig::Mqtt(config.clone());
    let before = owned(deployment, Some(instance)).await?;
    if !probe_target_valid(&before, source_id, &expected)? {
        bail!("MQTT readiness target is not running or changed");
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

async fn owned_socket_inodes(id: &str, config: &MqttConfig) -> Result<HashSet<u64>> {
    let before: Vec<Value> = serde_json::from_str(&crate::docker::cmd(&["inspect", id]).await?)?;
    let before = before.first().context("missing existing MQTT worker")?;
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
        bail!("existing MQTT worker has unexpected network, process or configuration ownership");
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
    let after = after.first().context("existing MQTT worker disappeared")?;
    if !running(after)
        || before["State"]["Pid"] != after["State"]["Pid"]
        || before["State"]["StartedAt"] != after["State"]["StartedAt"]
        || before["Id"] != after["Id"]
    {
        bail!("existing MQTT worker changed during socket inspection");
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
    config: &MqttConfig,
    own: Option<&MqttConfig>,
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
            .context("could not identify existing MQTT sockets before restart")?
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
    fn resource_matching_requires_host_network_private_pid_and_mqtt_labels() {
        let config = MqttConfig::default();
        let valid = json!({
            "HostConfig": {
                "NetworkMode": "host",
                "PidMode": ""
            },
            "Config": {
                "Labels": {
                    "io.protocol-target-lab.mqtt-response-schema": "1",
                    "io.protocol-target-lab.mqtt-packet-size": "full-v1",
                    "io.protocol-target-lab.mosquitto-patches": "full-packet-size-v1",
                    "io.protocol-target-lab.mqtt-client-schema": "1",
                    "io.protocol-target-lab.mosquitto-version": "2.0.18"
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
            "io.protocol-target-lab.mqtt-response-schema",
            "io.protocol-target-lab.mqtt-packet-size",
            "io.protocol-target-lab.mosquitto-patches",
            "io.protocol-target-lab.mqtt-client-schema",
            "io.protocol-target-lab.mosquitto-version",
        ] {
            let mut bad = valid.clone();
            bad["Config"]["Labels"][label] = json!("wrong");
            assert!(!matches_resource(&config, &bad), "{label}");
        }
    }

    #[test]
    fn probe_target_validation_rejects_stopped_or_replaced_container() {
        let config = MqttConfig::default();
        let expected = ProtocolConfig::from(config);
        let valid = json!({
            "Id": "cid-1",
            "State": {"Running": true},
            "HostConfig": {"NetworkMode": "host", "PidMode": ""},
            "Config": {
                "Labels": {
                    (crate::docker::HASH): expected.fingerprint(),
                    "io.protocol-target-lab.mqtt-response-schema": "1",
                    "io.protocol-target-lab.mqtt-packet-size": "full-v1",
                    "io.protocol-target-lab.mosquitto-patches": "full-packet-size-v1",
                    "io.protocol-target-lab.mqtt-client-schema": "1",
                    "io.protocol-target-lab.mosquitto-version": "2.0.18"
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
        let config = MqttConfig {
            bind_ip: "127.0.0.1".into(),
            port,
            ..MqttConfig::default()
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
