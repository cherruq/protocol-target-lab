use super::config::RtcpConfig;
use crate::{
    docker::{container_id, matches, owned, running},
    model::ProtocolConfig,
};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const OBSERVER_HOST: &str = "127.0.0.1";
pub const OBSERVER_PORT: u16 = 18082;
pub const RUNTIME_LABEL: &str = "io.protocol-target-lab.rtcp-runtime-id";

pub fn service_args(
    config: &RtcpConfig,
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
        .context("RTCP runtime nonce missing")?;
    if id.len() != 32
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        bail!("invalid RTCP runtime nonce");
    }
    let env = value["Config"]["Env"]
        .as_array()
        .context("RTCP environment missing")?;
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
        bail!("RTCP runtime nonce label/environment mismatch");
    }
    Ok(id.into())
}

pub fn matches_resource(_: &RtcpConfig, value: &Value) -> bool {
    let empty =
        |field: &Value| field.is_null() || field.as_object().is_some_and(|map| map.is_empty());
    value["HostConfig"]["NetworkMode"] == "host"
        && empty(&value["HostConfig"]["PortBindings"])
        && value["Config"]["Labels"]["io.protocol-target-lab.rtcp-response-schema"] == "1"
        && value["Config"]["Labels"]["io.protocol-target-lab.rtcp-client-schema"] == "1"
        && value["Config"]["Labels"]["io.protocol-target-lab.rtcp-observer-schema"] == "1"
        && runtime_id(value).is_ok()
}

pub fn observer_client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(std::time::Duration::from_secs(2))
        .build()?)
}

pub async fn observer_get(client: &reqwest::Client, path: &str) -> Result<Value> {
    let mut response = client
        .get(format!("http://{OBSERVER_HOST}:{OBSERVER_PORT}{path}"))
        .send()
        .await?;
    if response.status() != 200 {
        bail!("RTCP receiver observer returned {}", response.status());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > 65536 {
            bail!("RTCP receiver observer response exceeded 64 KiB");
        }
        body.extend_from_slice(&chunk);
    }
    Ok(serde_json::from_slice(&body)?)
}

pub fn validate_observer_status(
    status: &Value,
    config: &RtcpConfig,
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
        .ok_or_else(|| anyhow::anyhow!("RTCP observer missing valid boot identity"))?;
    let counter = status["counter"]
        .as_u64()
        .ok_or_else(|| anyhow::anyhow!("RTCP observer missing counter"))?;
    if status["schema_version"] != 1
        || status["implementation"] != "stdlib-rfc3550-rtcp-v2"
        || status["packet_profile"] != "sr-sdes"
        || status["runtime_id"] != nonce
        || status["max_packet_size"] != config.max_packet_size
        || status["udp_bound"] != json!([config.bind_ip, config.port])
    {
        bail!("RTCP observer configuration, schema, profile, or runtime identity mismatch");
    }
    Ok((boot.to_owned(), counter))
}

pub async fn probe(
    config: &RtcpConfig,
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
    .map_err(|_| anyhow::anyhow!("RTCP readiness exceeded its absolute 3-second deadline"))??;
    if tokio::time::Instant::now() >= deadline {
        bail!("RTCP readiness exceeded its absolute 3-second deadline");
    }
    Ok(())
}

async fn probe_inner(
    config: &RtcpConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
    deadline: tokio::time::Instant,
) -> Result<()> {
    let protocol_config = ProtocolConfig::Rtcp(config.clone());
    let before = owned(deployment, Some(instance)).await?;
    if before.len() != 1
        || container_id(&before[0])? != source_id
        || !running(&before[0])
        || !matches(&before[0], &protocol_config)
    {
        bail!("RTCP readiness target changed");
    }
    let nonce = runtime_id(&before[0])?;
    let client = observer_client()?;
    let status = observer_get(&client, "/v1/status").await?;
    let (boot, after) = validate_observer_status(&status, config, &nonce)?;

    let packet_nonce = uuid::Uuid::new_v4();
    let bytes = packet_nonce.as_bytes();
    let word = |i| u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    let ssrc = word(0);
    let ntp_msw = word(4);
    let ntp_lsw = word(8);
    let stamp = word(12);
    let packets = word(8);
    let octets = word(0);
    let cname = format!("plab-{}", &packet_nonce.simple().to_string()[..16]);

    let mut raw = vec![0x80, 200, 0, 6];
    for value in [ssrc, ntp_msw, ntp_lsw, stamp, packets, octets] {
        raw.extend_from_slice(&value.to_be_bytes());
    }
    let mut sdes = Vec::from(ssrc.to_be_bytes());
    sdes.extend_from_slice(&[1, cname.len() as u8]);
    sdes.extend_from_slice(cname.as_bytes());
    sdes.push(0);
    while sdes.len() % 4 != 0 {
        sdes.push(0);
    }
    raw.extend_from_slice(&[0x81, 202]);
    raw.extend_from_slice(&((sdes.len() / 4) as u16).to_be_bytes());
    raw.extend_from_slice(&sdes);

    let sha = format!("{:x}", Sha256::digest(&raw));
    let cname_sha = format!("{:x}", Sha256::digest(cname.as_bytes()));
    let empty_sha = format!("{:x}", Sha256::digest([]));
    let ntp64_hex = format!("{ntp_msw:08x}{ntp_lsw:08x}");

    let socket = tokio::net::UdpSocket::bind("0.0.0.0:0").await?;
    socket
        .send_to(&raw, (config.probe_ip(), config.port))
        .await?;

    loop {
        let observed = observer_get(
            &client,
            &format!("/v1/observations?after={after}&raw_sha256={sha}"),
        )
        .await?;
        if observed["schema_version"] != 1 || observed["boot_id"] != boot {
            bail!("RTCP observer identity changed during readiness");
        }
        if observed["events"].as_array().is_some_and(|events| {
            events.iter().any(|event| {
                let rtcp = &event["rtcp"];
                let sr = &rtcp["primary_sr"];
                event["boot_id"] == boot
                    && event["event_id"].as_u64().is_some_and(|n| n > after)
                    && event["accepted"] == true
                    && event["raw"]["sha256"] == sha
                    && event["raw"]["length"] == raw.len()
                    && rtcp["packet_profile"] == "sr-sdes"
                    && rtcp["cname"] == cname
                    && rtcp["cname_data"]["sha256"] == cname_sha
                    && sr["ssrc"] == ssrc
                    && sr["ntp_msw"] == ntp_msw
                    && sr["ntp_lsw"] == ntp_lsw
                    && sr["ntp64_hex"] == ntp64_hex
                    && sr["rtp_timestamp"] == stamp
                    && sr["sender_packet_count"] == packets
                    && sr["sender_octet_count"] == octets
                    && sr["report_count"] == 0
                    && sr["report_blocks"]["length"] == 0
                    && sr["report_blocks"]["sha256"] == empty_sha
                    && sr["profile_extension"]["length"] == 0
            })
        }) {
            break;
        }
        if tokio::time::Instant::now() >= deadline {
            bail!("RTCP readiness: no fresh matching UDP receive observation");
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
        bail!("RTCP readiness target changed during observation");
    }
    Ok(())
}

async fn check_udp_port(config: &RtcpConfig) -> Result<()> {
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
                    "RTCP private observer endpoint {OBSERVER_HOST}:{OBSERVER_PORT} is unavailable"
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
                "RTCP private observer endpoint {OBSERVER_HOST}:{OBSERVER_PORT} conflicts with another listener"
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
                "RTCP private observer endpoint {OBSERVER_HOST}:{OBSERVER_PORT} may conflict with wildcard IPv6 listener"
            );
        }
    }
    Ok(())
}

fn is_bound_udp_state(state: &str) -> bool {
    // Linux /proc/net/udp{,6} uses "07" for unconnected bound sockets and "01" for connected UDP sockets.
    state == "07" || state == "01"
}

fn check_proc_udp_conflicts(table: &str, config: &RtcpConfig, own: &RtcpConfig) -> Result<()> {
    let mut skipped_own = false;
    for line in table.lines().skip(1) {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.len() < 4 || !is_bound_udp_state(fields[3]) {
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
    Ok(())
}

fn check_proc_udp6_conflicts(table: &str, config: &RtcpConfig) -> Result<()> {
    for line in table.lines().skip(1) {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.len() < 4 || !is_bound_udp_state(fields[3]) {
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

pub async fn preflight(config: &RtcpConfig, own: Option<&RtcpConfig>) -> Result<()> {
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
    let own = own.context("owned RTCP endpoint missing")?;
    check_proc_udp_conflicts(&std::fs::read_to_string("/proc/net/udp")?, config, own)?;
    let udp6 = match std::fs::read_to_string("/proc/net/udp6") {
        Ok(value) => value,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error).context("cannot inspect IPv6 UDP listeners"),
    };
    check_proc_udp6_conflicts(&udp6, config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::rtcp::rtcp_receiver::config::PacketProfile;

    #[test]
    fn matches_resource_enforces_host_network_schema_labels_and_runtime_nonce() {
        let config = RtcpConfig::default();
        let nonce = "0123456789abcdef0123456789abcdef";
        let valid = json!({
            "HostConfig": {
                "NetworkMode": "host",
                "PortBindings": {}
            },
            "Config": {
                "Env": [format!("PLAB_RUNTIME_ID={nonce}")],
                "Labels": {
                    "io.protocol-target-lab.rtcp-response-schema": "1",
                    "io.protocol-target-lab.rtcp-client-schema": "1",
                    "io.protocol-target-lab.rtcp-observer-schema": "1",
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
                json!({"18082/tcp": [{"HostIp": "0.0.0.0", "HostPort": "18082"}]}),
            ),
            (
                "/Config/Labels/io.protocol-target-lab.rtcp-observer-schema",
                json!("0"),
            ),
            (
                "/Config/Labels/io.protocol-target-lab.rtcp-runtime-id",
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
    fn validate_observer_status_rejects_mismatched_endpoint_profile_or_runtime_id() {
        let config = RtcpConfig {
            bind_ip: "127.0.0.1".into(),
            port: 15005,
            max_packet_size: 1500,
            packet_profile: PacketProfile::SrSdes,
        };
        let nonce = "0123456789abcdef0123456789abcdef";
        let boot = "fedcba9876543210fedcba9876543210";
        let status = json!({
            "schema_version": 1,
            "implementation": "stdlib-rfc3550-rtcp-v2",
            "packet_profile": "sr-sdes",
            "boot_id": boot,
            "runtime_id": nonce,
            "counter": 4,
            "max_packet_size": 1500,
            "udp_bound": ["127.0.0.1", 15005]
        });
        assert_eq!(
            validate_observer_status(&status, &config, nonce).unwrap(),
            (boot.to_owned(), 4)
        );
        for (key, value) in [
            ("runtime_id", json!("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")),
            ("packet_profile", json!("rr")),
            ("udp_bound", json!(["0.0.0.0", 5005])),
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

    #[test]
    fn proc_udp_preflight_detects_both_unconnected_07_and_connected_01_conflicts() {
        let own = RtcpConfig::default();
        let candidate = RtcpConfig::default();
        // Port 5005 = 0x138D, 0.0.0.0 = 00000000, 127.0.0.1 = 0100007F
        let own_only = "  sl  local_address rem_address st\n   0: 00000000:138D 00000000:0000 07\n";
        assert!(check_proc_udp_conflicts(own_only, &candidate, &own).is_ok());

        let conflict_01 = "  sl  local_address rem_address st\n   0: 00000000:138D 00000000:0000 07\n   1: 0100007F:138D 0100007F:9C40 01\n";
        assert!(check_proc_udp_conflicts(conflict_01, &candidate, &own).is_err());

        let udp6_conflict_01 = "  sl  local_address rem_address st\n   0: 00000000000000000000000000000000:138D 00000000000000000000000000000000:9C40 01\n";
        assert!(check_proc_udp6_conflicts(udp6_conflict_01, &candidate).is_err());
    }
}
