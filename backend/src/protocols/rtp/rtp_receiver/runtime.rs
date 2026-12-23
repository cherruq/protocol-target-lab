use super::config::RtpConfig;
use crate::{
    docker::{container_id, matches, owned, running},
    model::ProtocolConfig,
};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const OBSERVER_HOST: &str = "127.0.0.1";
pub const OBSERVER_PORT: u16 = 18081;
pub const RUNTIME_LABEL: &str = "io.protocol-target-lab.rtp-runtime-id";

pub fn service_args(
    config: &RtpConfig,
    immutable_image: String,
    args: &mut Vec<String>,
) -> Result<()> {
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    args.extend([
        "--label".into(),
        format!("{RUNTIME_LABEL}={nonce}"),
        "--env".into(),
        format!("PLAB_RUNTIME_ID={nonce}"),
        immutable_image,
        "--config-json".into(),
        serde_json::to_string(config)?,
    ]);
    Ok(())
}

pub fn runtime_id(value: &Value) -> Result<String> {
    let id = value["Config"]["Labels"][RUNTIME_LABEL]
        .as_str()
        .context("RTP runtime nonce missing")?;
    if id.len() != 32
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        bail!("invalid RTP runtime nonce");
    }
    let env = value["Config"]["Env"]
        .as_array()
        .context("RTP environment missing")?;
    let expected = format!("PLAB_RUNTIME_ID={id}");
    if env
        .iter()
        .filter(|item| {
            item.as_str()
                .is_some_and(|text| text.starts_with("PLAB_RUNTIME_ID="))
        })
        .count()
        != 1
        || !env.iter().any(|item| item == &expected)
    {
        bail!("RTP runtime nonce label/environment mismatch");
    }
    Ok(id.into())
}

pub fn matches_resource(_: &RtpConfig, value: &Value) -> bool {
    let empty =
        |field: &Value| field.is_null() || field.as_object().is_some_and(|map| map.is_empty());
    value["HostConfig"]["NetworkMode"] == "host"
        && empty(&value["HostConfig"]["PortBindings"])
        && value["Config"]["Labels"]["io.protocol-target-lab.rtp-response-schema"] == "1"
        && value["Config"]["Labels"]["io.protocol-target-lab.rtp-client-schema"] == "1"
        && value["Config"]["Labels"]["io.protocol-target-lab.rtp-observer-schema"] == "1"
        && runtime_id(value).is_ok()
}

pub fn observer_client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(2))
        .build()?)
}

pub async fn observer_get(client: &reqwest::Client, path: &str) -> Result<Value> {
    let mut response = client
        .get(format!("http://{OBSERVER_HOST}:{OBSERVER_PORT}{path}"))
        .send()
        .await?;
    if response.status() != 200 {
        bail!("RTP receiver observer returned {}", response.status());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > 65536 {
            bail!("RTP receiver observer response exceeded 64 KiB");
        }
        body.extend_from_slice(&chunk);
    }
    Ok(serde_json::from_slice(&body)?)
}

pub fn validate_observer_status(
    status: &Value,
    config: &RtpConfig,
    nonce: &str,
) -> Result<(String, u64)> {
    let boot = status["boot_id"]
        .as_str()
        .filter(|value| {
            value.len() == 32
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
        .ok_or_else(|| anyhow::anyhow!("RTP observer missing valid boot identity"))?;
    let counter = status["counter"]
        .as_u64()
        .ok_or_else(|| anyhow::anyhow!("RTP observer missing counter"))?;
    if status["schema_version"] != 1
        || status["implementation"] != "stdlib-rfc3550-v2"
        || status["runtime_id"] != nonce
        || status["max_packet_size"] != config.max_packet_size
        || status["udp_bound"] != json!([config.bind_ip, config.port])
    {
        bail!("RTP observer configuration, schema, or runtime identity mismatch");
    }
    Ok((boot.to_owned(), counter))
}

pub async fn probe(
    config: &RtpConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
    tokio::time::timeout_at(
        deadline,
        probe_inner(config, deployment, instance, source_id, deadline),
    )
    .await
    .map_err(|_| anyhow::anyhow!("RTP readiness exceeded its absolute 3-second deadline"))??;
    if tokio::time::Instant::now() >= deadline {
        bail!("RTP readiness exceeded its absolute 3-second deadline");
    }
    Ok(())
}

async fn probe_inner(
    config: &RtpConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
    deadline: tokio::time::Instant,
) -> Result<()> {
    let protocol_config = ProtocolConfig::Rtp(config.clone());
    let before = owned(deployment, Some(instance)).await?;
    if before.len() != 1
        || container_id(&before[0])? != source_id
        || !running(&before[0])
        || !matches(&before[0], &protocol_config)
    {
        bail!("RTP readiness target changed");
    }
    let nonce = runtime_id(&before[0])?;
    let client = observer_client()?;
    let status = observer_get(&client, "/v1/status").await?;
    let (boot, after) = validate_observer_status(&status, config, &nonce)?;

    let packet_nonce = uuid::Uuid::new_v4();
    let bytes = packet_nonce.as_bytes();
    let mut packet = vec![0x80, 96];
    packet.extend_from_slice(&bytes[..10]);
    packet.extend_from_slice(bytes);
    let raw = format!("{:x}", Sha256::digest(&packet));
    let payload = format!("{:x}", Sha256::digest(bytes));
    let socket = tokio::net::UdpSocket::bind("0.0.0.0:0").await?;
    socket
        .send_to(&packet, (config.probe_ip(), config.port))
        .await?;

    loop {
        let seen = observer_get(
            &client,
            &format!("/v1/observations?after={after}&raw_sha256={raw}"),
        )
        .await?;
        if seen["schema_version"] != 1 || seen["boot_id"] != boot {
            bail!("RTP observer identity changed during readiness");
        }
        if seen["events"].as_array().is_some_and(|events| {
            events.iter().any(|event| {
                let rtp = &event["rtp"];
                event["boot_id"] == boot
                    && event["event_id"].as_u64().is_some_and(|n| n > after)
                    && event["accepted"] == true
                    && event["raw"]["sha256"] == raw
                    && event["raw"]["length"] == packet.len()
                    && rtp["version"] == 2
                    && rtp["payload_type"] == 96
                    && rtp["sequence"] == u16::from_be_bytes([bytes[0], bytes[1]])
                    && rtp["timestamp"]
                        == u32::from_be_bytes([bytes[2], bytes[3], bytes[4], bytes[5]])
                    && rtp["ssrc"] == u32::from_be_bytes([bytes[6], bytes[7], bytes[8], bytes[9]])
                    && rtp["payload"]["length"] == 16
                    && rtp["payload"]["sha256"] == payload
            })
        }) {
            break;
        }
        if tokio::time::Instant::now() >= deadline {
            bail!("RTP readiness: no fresh matching UDP receive observation");
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    let after_owned = owned(deployment, Some(instance)).await?;
    if after_owned.len() != 1
        || container_id(&after_owned[0])? != source_id
        || !running(&after_owned[0])
        || !matches(&after_owned[0], &protocol_config)
        || before[0]["State"]["Pid"] != after_owned[0]["State"]["Pid"]
        || before[0]["State"]["StartedAt"] != after_owned[0]["State"]["StartedAt"]
    {
        bail!("RTP readiness target changed during observation");
    }
    Ok(())
}

async fn check_udp_port(config: &RtpConfig) -> Result<()> {
    let socket =
        std::net::UdpSocket::bind((config.bind_ip.as_str(), config.port)).with_context(|| {
            format!(
                "config.bind_ip/config.port: UDP {}:{} is unavailable",
                config.bind_ip, config.port
            )
        })?;
    drop(socket);
    Ok(())
}

async fn check_observer_port(has_own: bool) -> Result<()> {
    if !has_own {
        let listener =
            std::net::TcpListener::bind((OBSERVER_HOST, OBSERVER_PORT)).with_context(|| {
                format!(
                    "RTP private observer endpoint {OBSERVER_HOST}:{OBSERVER_PORT} is unavailable"
                )
            })?;
        drop(listener);
        return Ok(());
    }
    let mut skipped_own = false;
    for line in std::fs::read_to_string("/proc/net/tcp")?.lines().skip(1) {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.len() < 4 || fields[3] != "0A" {
            continue;
        }
        let Some((address, port)) = fields[1].split_once(':') else {
            continue;
        };
        if u16::from_str_radix(port, 16)? != OBSERVER_PORT {
            continue;
        }
        let ip =
            std::net::Ipv4Addr::from(u32::from_str_radix(address, 16)?.to_le_bytes()).to_string();
        if ip == OBSERVER_HOST && !skipped_own {
            skipped_own = true;
            continue;
        }
        if ip == "0.0.0.0" || ip == OBSERVER_HOST {
            bail!(
                "RTP private observer endpoint {OBSERVER_HOST}:{OBSERVER_PORT} conflicts with another listener"
            );
        }
    }
    let tcp6 = match std::fs::read_to_string("/proc/net/tcp6") {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error).context("cannot inspect IPv6 TCP listeners"),
    };
    for line in tcp6.lines().skip(1) {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.len() < 4 || fields[3] != "0A" {
            continue;
        }
        if let Some((address, port)) = fields[1].split_once(':')
            && address == "00000000000000000000000000000000"
            && u16::from_str_radix(port, 16)? == OBSERVER_PORT
        {
            bail!(
                "RTP private observer endpoint {OBSERVER_HOST}:{OBSERVER_PORT} may conflict with wildcard IPv6 listener"
            );
        }
    }
    Ok(())
}

pub async fn preflight(config: &RtpConfig, own: Option<&RtpConfig>) -> Result<()> {
    let address_check = std::net::UdpSocket::bind((config.bind_ip.as_str(), 0))
        .context("config.bind_ip: address is not available on this host")?;
    drop(address_check);
    check_observer_port(own.is_some()).await?;
    let overlap = own.is_some_and(|current| {
        current.port == config.port
            && (current.bind_ip == config.bind_ip
                || current.bind_ip == "0.0.0.0"
                || config.bind_ip == "0.0.0.0")
    });
    if !overlap {
        return check_udp_port(config).await;
    }
    let own = own.context("owned RTP endpoint missing")?;
    let mut skipped_own = false;
    for line in std::fs::read_to_string("/proc/net/udp")?.lines().skip(1) {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.len() < 4 || fields[3] != "07" {
            continue;
        }
        let Some((address, port)) = fields[1].split_once(':') else {
            continue;
        };
        let port = u16::from_str_radix(port, 16)?;
        if port != config.port {
            continue;
        }
        let ip =
            std::net::Ipv4Addr::from(u32::from_str_radix(address, 16)?.to_le_bytes()).to_string();
        if ip == own.bind_ip && port == own.port && !skipped_own {
            skipped_own = true;
            continue;
        }
        if config.bind_ip == "0.0.0.0" || ip == "0.0.0.0" || ip == config.bind_ip {
            bail!("config.port: another UDP listener conflicts with requested endpoint");
        }
    }
    let udp6 = match std::fs::read_to_string("/proc/net/udp6") {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error).context("cannot inspect IPv6 UDP listeners"),
    };
    for line in udp6.lines().skip(1) {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.len() < 4 || fields[3] != "07" {
            continue;
        }
        if let Some((address, port)) = fields[1].split_once(':')
            && address == "00000000000000000000000000000000"
            && u16::from_str_radix(port, 16)? == config.port
        {
            bail!("config.port: wildcard IPv6 UDP listener may conflict");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_resource_enforces_host_network_schema_labels_and_runtime_nonce() {
        let config = RtpConfig::default();
        let nonce = "0123456789abcdef0123456789abcdef";
        let valid = json!({
            "HostConfig": {
                "NetworkMode": "host",
                "PortBindings": {}
            },
            "Config": {
                "Env": [format!("PLAB_RUNTIME_ID={nonce}")],
                "Labels": {
                    "io.protocol-target-lab.rtp-response-schema": "1",
                    "io.protocol-target-lab.rtp-client-schema": "1",
                    "io.protocol-target-lab.rtp-observer-schema": "1",
                    (RUNTIME_LABEL): nonce
                }
            }
        });
        assert!(matches_resource(&config, &valid));
        assert_eq!(runtime_id(&valid).unwrap(), nonce);

        for (pointer, value) in [
            ("/HostConfig/NetworkMode", json!("bridge")),
            (
                "/HostConfig/PortBindings",
                json!({"18081/tcp": [{"HostIp": "0.0.0.0", "HostPort": "18081"}]}),
            ),
            (
                "/Config/Labels/io.protocol-target-lab.rtp-observer-schema",
                json!("0"),
            ),
            (
                "/Config/Labels/io.protocol-target-lab.rtp-runtime-id",
                json!("invalid"),
            ),
            (
                "/Config/Env",
                json!(["PLAB_RUNTIME_ID=ffffffffffffffffffffffffffffffff"]),
            ),
        ] {
            let mut bad = valid.clone();
            *bad.pointer_mut(pointer).unwrap() = value;
            assert!(!matches_resource(&config, &bad), "{pointer}");
        }
    }

    #[test]
    fn validate_observer_status_rejects_mismatched_endpoint_or_runtime_id() {
        let config = RtpConfig {
            bind_ip: "127.0.0.1".into(),
            port: 15004,
            max_packet_size: 1500,
        };
        let nonce = "0123456789abcdef0123456789abcdef";
        let boot = "fedcba9876543210fedcba9876543210";
        let status = json!({
            "schema_version": 1,
            "implementation": "stdlib-rfc3550-v2",
            "boot_id": boot,
            "runtime_id": nonce,
            "counter": 4,
            "max_packet_size": 1500,
            "udp_bound": ["127.0.0.1", 15004]
        });
        assert_eq!(
            validate_observer_status(&status, &config, nonce).unwrap(),
            (boot.to_owned(), 4)
        );
        for (key, value) in [
            ("runtime_id", json!("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")),
            ("udp_bound", json!(["0.0.0.0", 5004])),
            ("max_packet_size", json!(2048)),
            ("schema_version", json!(2)),
            ("boot_id", json!("short")),
        ] {
            let mut bad = status.clone();
            bad[key] = value;
            assert!(
                validate_observer_status(&bad, &config, nonce).is_err(),
                "{key}"
            );
        }
    }
}
