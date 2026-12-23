use super::config::{OBSERVER_HOST, OBSERVER_PORT, RUNTIME_LABEL, VxlanConfig, address};
use crate::{
    docker::{container_id, matches, owned, running},
    framework::Failure,
    model::ProtocolConfig,
};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

pub fn service_args(
    config: &VxlanConfig,
    immutable_image: String,
    args: &mut Vec<String>,
) -> Result<()> {
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    args.extend([
        "--user".into(),
        "0:0".into(),
        "--cap-drop".into(),
        "ALL".into(),
        "--cap-add".into(),
        "NET_BIND_SERVICE".into(),
        "--ipc".into(),
        "private".into(),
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

pub fn runtime_id(v: &Value) -> Result<String> {
    let id = v["Config"]["Labels"][RUNTIME_LABEL]
        .as_str()
        .context("VXLAN runtime nonce missing")?;
    if id.len() != 32
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        bail!("invalid VXLAN runtime nonce");
    }
    let env = v["Config"]["Env"]
        .as_array()
        .context("VXLAN environment missing")?;
    let expected = format!("PLAB_RUNTIME_ID={id}");
    if env
        .iter()
        .filter(|v| {
            v.as_str()
                .is_some_and(|s| s.starts_with("PLAB_RUNTIME_ID="))
        })
        .count()
        != 1
        || !env.iter().any(|v| v == &expected)
    {
        bail!("VXLAN runtime nonce label/environment mismatch");
    }
    Ok(id.into())
}

pub fn container_matches(v: &Value) -> bool {
    let empty = |v: &Value| v.is_null() || v.as_object().is_some_and(|m| m.is_empty());
    v["HostConfig"]["NetworkMode"] == "host"
        && v["Config"]["User"] == "0:0"
        && v["HostConfig"]["Privileged"] == false
        && v["HostConfig"]["IpcMode"] == "private"
        && ["", "private"].contains(&v["HostConfig"]["PidMode"].as_str().unwrap_or("invalid"))
        && empty(&v["HostConfig"]["PortBindings"])
        && v["Mounts"].as_array().is_some_and(|a| a.is_empty())
        && v["HostConfig"]["Devices"]
            .as_array()
            .is_some_and(|a| a.is_empty())
        && v["HostConfig"]["CapDrop"] == json!(["ALL"])
        && (v["HostConfig"]["CapAdd"] == json!(["NET_BIND_SERVICE"])
            || v["HostConfig"]["CapAdd"] == json!(["CAP_NET_BIND_SERVICE"]))
        && ["response", "control", "observer", "client"]
            .iter()
            .all(|k| {
                v["Config"]["Labels"][format!("io.protocol-target-lab.vxlan-{k}-schema")] == "1"
            })
        && runtime_id(v).is_ok()
}

/// Fixed independent /proc inspection via Docker's exact container identity.
/// PID 1 is the process mapped to Docker inspect State.Pid; the client never gets
/// the Docker socket. No state observer claims are trusted for socket ownership.
const SOCKET_PROBE: &str = r#"import os,sys,json,socket
expected=json.loads(sys.argv[1]);want={(p,ip,int(port)) for p,ip,port in expected};found={}
inodes=set()
for name in os.listdir('/proc/1/fd'):
 try:
  target=os.readlink('/proc/1/fd/'+name)
  if target.startswith('socket:[') and target.endswith(']'):inodes.add(target[8:-1])
 except FileNotFoundError:pass
if len(inodes)>128:raise RuntimeError('VXLAN source socket bound exceeded')
for proto in ('tcp','udp'):
 with open('/proc/1/net/'+proto) as f:
  next(f)
  for n,line in enumerate(f):
   if n>100000:raise RuntimeError('VXLAN socket table inspection bound exceeded')
   a=line.split()
   if len(a)<10 or a[9] not in inodes or (proto=='tcp' and a[3]!='0A') or (proto=='udp' and a[3] not in ('07','01')):continue
   ip,port=a[1].split(':');ip=socket.inet_ntoa(bytes.fromhex(ip)[::-1]);key=(proto,ip,int(port,16))
   if key in want:
    name=':'.join(map(str,key))
    if name in found:raise RuntimeError('VXLAN duplicate source socket')
    found[name]=a[9]
if len(found)!=len(want):raise RuntimeError('VXLAN exact source PID does not own all three endpoints')
print(json.dumps(found,sort_keys=True))
"#;

async fn socket_identity(v: &Value, c: &VxlanConfig) -> Result<Value> {
    if v["State"]["Pid"].as_u64().unwrap_or(0) == 0 {
        bail!("VXLAN source PID is not running");
    }
    let endpoints = json!([
        ["udp", c.bind_ip, c.port],
        ["udp", c.bind_ip, c.source_port],
        ["tcp", OBSERVER_HOST, OBSERVER_PORT]
    ])
    .to_string();
    let args = vec![
        "exec".into(),
        "--user".into(),
        "0:0".into(),
        container_id(v)?,
        "python3".into(),
        "-I".into(),
        "-c".into(),
        SOCKET_PROBE.into(),
        endpoints,
    ];
    let result: Value = serde_json::from_str(
        &crate::docker::command(&args)
            .await
            .context("VXLAN source socket ownership inspection failed")?,
    )?;
    if result.as_object().is_none_or(|o| o.len() != 3) {
        bail!("invalid VXLAN source socket ownership result");
    }
    Ok(result)
}

async fn observer_status() -> Result<Value> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(std::time::Duration::from_secs(1))
        .build()?;
    let mut response = client
        .get(format!("http://{OBSERVER_HOST}:{OBSERVER_PORT}/v1/status"))
        .send()
        .await?;
    if response.status() != 200 {
        bail!("VXLAN private observer returned {}", response.status());
    }
    let mut body = vec![];
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > 65536 {
            bail!("VXLAN private response exceeded 64 KiB");
        }
        body.extend_from_slice(&chunk);
    }
    Ok(serde_json::from_slice(&body)?)
}

pub fn status_matches(s: &Value, c: &VxlanConfig, nonce: &str) -> Result<()> {
    if s["schema_version"] != 1
        || s["protocol"] != "vxlan"
        || s["runtime_id"] != nonce
        || s["config_sha256"] != c.observer_hash()?
        || s["worker_ready_after_bind"] != true
        || s["event_loop_age_ms"].as_u64().is_none_or(|n| n > 2000)
        || s["receiver"]["bind_ip"] != c.bind_ip
        || s["receiver"]["port"] != c.port
        || s["receiver"]["source_port"] != c.source_port
        || s["receiver"]["peer_ip"] != c.peer_ip
        || s["receiver"]["peer_port"] != c.peer_port
        || s["scenario"]["mode"] != c.scenario.mode()
        || s["vni"] != c.vni
        || s["reply_inner_size"] != 42 + c.reply_padding
    {
        bail!("VXLAN observer readiness, heartbeat, endpoint or identity mismatch");
    }
    uuid::Uuid::parse_str(
        s["boot_id"]
            .as_str()
            .context("VXLAN boot identity missing")?,
    )?;
    Ok(())
}

pub async fn snapshot(
    deployment: &str,
    instance: &str,
    source_id: &str,
    c: &VxlanConfig,
) -> Result<Value> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
    let task = async {
        let config: ProtocolConfig = c.clone().into();
        let before = owned(deployment, Some(instance)).await?;
        if before.len() != 1
            || container_id(&before[0])? != source_id
            || !running(&before[0])
            || !matches(&before[0], &config)
        {
            bail!("VXLAN target ownership/configuration changed");
        }
        let nonce = runtime_id(&before[0])?;
        let sockets = socket_identity(&before[0], c).await?;
        let sample_started = tokio::time::Instant::now();
        let status = observer_status().await?;
        status_matches(&status, c, &nonce)?;
        if socket_identity(&before[0], c).await? != sockets {
            bail!("VXLAN source endpoints changed during state observation");
        }
        let after = owned(deployment, Some(instance)).await?;
        if after.len() != 1
            || container_id(&after[0])? != source_id
            || !running(&after[0])
            || !matches(&after[0], &config)
            || after[0]["State"]["Pid"] != before[0]["State"]["Pid"]
            || after[0]["State"]["StartedAt"] != before[0]["State"]["StartedAt"]
        {
            bail!("VXLAN target changed during state observation");
        }
        if status["event_loop_age_ms"]
            .as_u64()
            .unwrap_or(u64::MAX)
            .saturating_add(sample_started.elapsed().as_millis() as u64)
            > 2000
        {
            bail!("VXLAN event-loop observation became stale during identity verification");
        }
        Ok::<Value, anyhow::Error>(status)
    };
    let result = tokio::time::timeout_at(deadline, task)
        .await
        .context("VXLAN readiness exceeded absolute 3-second deadline")??;
    if tokio::time::Instant::now() >= deadline {
        bail!("VXLAN readiness exceeded absolute 3-second deadline");
    }
    Ok(result)
}

pub async fn probe(
    config: &VxlanConfig,
    deployment: &str,
    instance: &str,
    source_id: &str,
) -> Result<()> {
    snapshot(deployment, instance, source_id, config).await?;
    Ok(())
}

async fn interfaces() -> Result<Vec<Value>> {
    let out = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        tokio::process::Command::new("ip")
            .args(["-j", "-4", "address", "show"])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context("VXLAN interface inspection timed out")??;
    if !out.status.success() || out.stdout.len() > 1024 * 1024 {
        bail!("config.address: cannot inspect existing IPv4 interfaces; iproute2 is required");
    }
    Ok(serde_json::from_slice(&out.stdout)?)
}

fn on_interface(item: &Value, ip: std::net::Ipv4Addr) -> bool {
    let exact = item["addr_info"].as_array().is_some_and(|rows| {
        rows.iter().any(|row| {
            row["local"]
                .as_str()
                .and_then(|s| s.parse::<std::net::Ipv4Addr>().ok())
                == Some(ip)
        })
    });
    exact
        || (ip.is_loopback()
            && item["flags"]
                .as_array()
                .is_some_and(|flags| flags.iter().any(|f| f == "LOOPBACK"))
            && item["addr_info"].as_array().is_some_and(|rows| {
                rows.iter().any(|row| {
                    let Some(local) = row["local"]
                        .as_str()
                        .and_then(|s| s.parse::<std::net::Ipv4Addr>().ok())
                        .filter(|v| v.is_loopback())
                    else {
                        return false;
                    };
                    let Some(prefix) = row["prefixlen"].as_u64().filter(|n| *n <= 32) else {
                        return false;
                    };
                    let mask = if prefix == 0 {
                        0
                    } else {
                        u32::MAX << (32 - prefix)
                    };
                    u32::from(ip) & mask == u32::from(local) & mask
                })
            }))
}

async fn require_local(ip: &str) -> Result<()> {
    let parsed = address(ip, false)?;
    if !interfaces().await?.iter().any(|i| on_interface(i, parsed)) {
        return Err(Failure::invalid_input(format!(
            "config.address: {ip} is not assigned locally; run the client on the configured counterpart without spoofing remote addresses"
        )));
    }
    Ok(())
}

fn overlap(a: &str, b: &str) -> bool {
    a == b
        || ["", "0.0.0.0", "::"].contains(&a)
        || b == "0.0.0.0"
        || a.parse::<std::net::Ipv6Addr>()
            .ok()
            .and_then(|v| v.to_ipv4_mapped())
            .is_some_and(|v| v.is_unspecified() || v.to_string() == b)
}

fn is_bound_udp_state(state: &str) -> bool {
    // Linux /proc/net/udp{,6} uses "07" for unconnected bound sockets and "01" for connected UDP sockets.
    state == "07" || state == "01"
}

fn check_proc_udp_conflicts(table: &str, ip: &str, port: u16, expect_own: bool) -> Result<()> {
    let mut skipped_own = false;
    for line in table.lines().skip(1) {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.len() < 4 || !is_bound_udp_state(fields[3]) {
            continue;
        }
        let Some((addr_hex, port_hex)) = fields[1].split_once(':') else {
            continue;
        };
        let entry_port = u16::from_str_radix(port_hex, 16)?;
        if entry_port != port {
            continue;
        }
        let entry_ip =
            std::net::Ipv4Addr::from(u32::from_str_radix(addr_hex, 16)?.to_le_bytes()).to_string();
        if expect_own && entry_ip == ip && !skipped_own {
            skipped_own = true;
            continue;
        }
        if entry_ip == "0.0.0.0" || entry_ip == ip {
            return Err(Failure::conflict(format!(
                "config VXLAN UDP endpoint {ip}:{port} conflicts with another host UDP listener"
            )));
        }
    }
    Ok(())
}

fn check_proc_udp6_conflicts(table: &str, ip: &str, port: u16) -> Result<()> {
    for line in table.lines().skip(1) {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.len() < 4 || !is_bound_udp_state(fields[3]) {
            continue;
        }
        if let Some((addr_hex, port_hex)) = fields[1].split_once(':')
            && addr_hex == "00000000000000000000000000000000"
            && u16::from_str_radix(port_hex, 16)? == port
        {
            return Err(Failure::conflict(format!(
                "config VXLAN UDP endpoint {ip}:{port} may conflict with wildcard IPv6 UDP listener"
            )));
        }
    }
    Ok(())
}

fn check_proc_tcp_observer_conflicts(table: &str, tcp6: &str, expect_own: bool) -> Result<()> {
    let mut skipped_own = false;
    for line in table.lines().skip(1) {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.len() < 4 || fields[3] != "0A" {
            continue;
        }
        let Some((addr_hex, port_hex)) = fields[1].split_once(':') else {
            continue;
        };
        if u16::from_str_radix(port_hex, 16)? != OBSERVER_PORT {
            continue;
        }
        let entry_ip =
            std::net::Ipv4Addr::from(u32::from_str_radix(addr_hex, 16)?.to_le_bytes()).to_string();
        if expect_own && entry_ip == OBSERVER_HOST && !skipped_own {
            skipped_own = true;
            continue;
        }
        if entry_ip == "0.0.0.0" || entry_ip == OBSERVER_HOST {
            return Err(Failure::conflict(format!(
                "config VXLAN observer endpoint {OBSERVER_HOST}:{OBSERVER_PORT} conflicts with another listener"
            )));
        }
    }
    for line in tcp6.lines().skip(1) {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.len() < 4 || fields[3] != "0A" {
            continue;
        }
        if let Some((addr_hex, port_hex)) = fields[1].split_once(':')
            && addr_hex == "00000000000000000000000000000000"
            && u16::from_str_radix(port_hex, 16)? == OBSERVER_PORT
        {
            return Err(Failure::conflict(format!(
                "config VXLAN observer endpoint {OBSERVER_HOST}:{OBSERVER_PORT} may conflict with wildcard IPv6 listener"
            )));
        }
    }
    Ok(())
}

fn read_proc_optional(path: &str) -> Result<String> {
    match std::fs::read_to_string(path) {
        Ok(value) => Ok(value),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(error).with_context(|| format!("cannot inspect {path}")),
    }
}

pub async fn preflight(
    c: &VxlanConfig,
    old: Option<&VxlanConfig>,
    source: Option<&str>,
) -> Result<()> {
    c.validate()?;
    // Read actual address membership even on hosts allowing nonlocal bind.
    require_local(&c.bind_ip).await?;
    // No host interface or routing changes.
    drop(
        std::net::UdpSocket::bind((c.bind_ip.as_str(), 0)).map_err(|_| {
            Failure::invalid_input("config.bind_ip: address is not available on this host")
        })?,
    );
    // Source PID ownership is required before exempting its existing endpoints.
    if old.is_some() && source.is_none() {
        bail!("VXLAN owned endpoint has no source identity");
    }
    if let (Some(old), Some(id)) = (old, source) {
        let values: Vec<Value> =
            serde_json::from_str(&crate::docker::cmd(&["inspect", id]).await?)?;
        if values.len() != 1 || !matches(&values[0], &old.clone().into()) {
            bail!("VXLAN old source identity changed before preflight");
        }
        socket_identity(&values[0], old).await?;
    }
    let ids = crate::docker::cmd(&["ps", "-q"]).await?;
    let all = if ids.trim().is_empty() {
        vec![]
    } else {
        let mut args = vec!["inspect".to_string()];
        args.extend(ids.split_whitespace().map(str::to_owned));
        serde_json::from_str::<Vec<Value>>(&crate::docker::command(&args).await?)?
    };
    let proc_udp = std::fs::read_to_string("/proc/net/udp")?;
    let proc_udp6 = read_proc_optional("/proc/net/udp6")?;
    let proc_tcp = std::fs::read_to_string("/proc/net/tcp")?;
    let proc_tcp6 = read_proc_optional("/proc/net/tcp6")?;

    for (proto, ip, port) in [
        ("udp", c.bind_ip.as_str(), c.port),
        ("udp", c.bind_ip.as_str(), c.source_port),
        ("tcp", OBSERVER_HOST, OBSERVER_PORT),
    ] {
        for v in &all {
            if v["Id"].as_str() == source {
                continue;
            }
            if let Some(ports) = v["NetworkSettings"]["Ports"].as_object() {
                for (k, values) in ports {
                    if !k.ends_with(&format!("/{proto}")) {
                        continue;
                    }
                    if values.as_array().is_some_and(|vs| {
                        vs.iter().any(|b| {
                            b["HostPort"].as_str() == Some(port.to_string().as_str())
                                && overlap(b["HostIp"].as_str().unwrap_or(""), ip)
                        })
                    }) {
                        return Err(Failure::conflict(format!(
                            "config VXLAN {proto} {ip}:{port}: conflicts with another Docker publication"
                        )));
                    }
                }
            }
        }
        let own = old.is_some_and(|o| {
            proto == "tcp" || (o.bind_ip == ip && [o.port, o.source_port].contains(&port))
        });
        if proto == "tcp" {
            if own {
                check_proc_tcp_observer_conflicts(&proc_tcp, &proc_tcp6, true)?;
            } else {
                drop(std::net::TcpListener::bind((ip, port)).map_err(|_| {
                    Failure::conflict(format!(
                        "config VXLAN observer endpoint {ip}:{port} is unavailable"
                    ))
                })?);
            }
        } else if own {
            check_proc_udp_conflicts(&proc_udp, ip, port, true)?;
            check_proc_udp6_conflicts(&proc_udp6, ip, port)?;
        } else {
            check_proc_udp_conflicts(&proc_udp, ip, port, false)?;
            check_proc_udp6_conflicts(&proc_udp6, ip, port)?;
            drop(std::net::UdpSocket::bind((ip, port)).map_err(|_| {
                Failure::conflict(format!(
                    "config VXLAN UDP endpoint {ip}:{port} is unavailable"
                ))
            })?);
        }
    }
    Ok(())
}

pub async fn client_preflight(c: &VxlanConfig) -> Result<()> {
    c.validate()?;
    require_local(&c.peer_ip).await?;
    // Only a client owns the configured peer receive port; startup never steals it.
    drop(
        std::net::UdpSocket::bind((c.peer_ip.as_str(), c.peer_port)).map_err(|_| {
            Failure::conflict(
                "config.test: peer receive address/port is unavailable here; run the same-image client on the configured counterpart; existing listener will not be evicted",
            )
        })?,
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adoption_requires_nonce_minimum_capability_and_private_namespaces() {
        let c: ProtocolConfig = VxlanConfig::default().into();
        let nonce = "0123456789abcdef0123456789abcdef";
        let mut v = json!({
            "Config": {
                "User": "0:0",
                "Env": [format!("PLAB_RUNTIME_ID={nonce}")],
                "Labels": {}
            },
            "HostConfig": {
                "NetworkMode": "host",
                "Privileged": false,
                "IpcMode": "private",
                "PidMode": "",
                "PortBindings": {},
                "Devices": [],
                "CapDrop": ["ALL"],
                "CapAdd": ["NET_BIND_SERVICE"]
            },
            "Mounts": []
        });
        v["Config"]["Labels"][crate::docker::HASH] = c.fingerprint().into();
        v["Config"]["Labels"][RUNTIME_LABEL] = nonce.into();
        for k in ["response", "control", "observer", "client"] {
            v["Config"]["Labels"][format!("io.protocol-target-lab.vxlan-{k}-schema")] = "1".into();
        }
        assert!(crate::docker::matches(&v, &c));

        let mut private_pid = v.clone();
        private_pid["HostConfig"]["PidMode"] = json!("private");
        assert!(crate::docker::matches(&private_pid, &c));

        for (key, val) in [
            ("CapAdd", json!(["NET_RAW"])),
            ("CapAdd", json!(["NET_BIND_SERVICE", "NET_ADMIN"])),
            ("NetworkMode", json!("bridge")),
            ("Privileged", json!(true)),
            ("PidMode", json!("host")),
            ("IpcMode", json!("host")),
        ] {
            let mut bad = v.clone();
            bad["HostConfig"][key] = val;
            assert!(!crate::docker::matches(&bad, &c), "{key}");
        }
        let mut bad = v.clone();
        bad["Config"]["Env"] = json!([
            format!("PLAB_RUNTIME_ID={nonce}"),
            format!("PLAB_RUNTIME_ID={nonce}")
        ]);
        assert!(!crate::docker::matches(&bad, &c));
        let mut bad = v;
        bad["Mounts"] = json!([{"Source": "/var/run/docker.sock"}]);
        assert!(!crate::docker::matches(&bad, &c));
    }

    #[test]
    fn assigned_address_membership_is_independent_of_socket_bind_policy() {
        let iface =
            json!({"flags": ["UP"], "addr_info": [{"local": "192.0.2.1"}, {"local": "192.0.2.2"}]});
        assert!(on_interface(&iface, "192.0.2.2".parse().unwrap()));
        assert!(!on_interface(&iface, "203.0.113.66".parse().unwrap()));
        assert!(!on_interface(&iface, "127.0.0.2".parse().unwrap()));
        assert!(on_interface(
            &json!({"flags": ["UP", "LOOPBACK"], "addr_info": [{"local": "127.0.0.1", "prefixlen": 8}]}),
            "127.0.0.2".parse().unwrap()
        ));
    }

    #[test]
    fn status_matches_validates_all_identity_and_config_fields() {
        let c = VxlanConfig::default();
        let nonce = "0123456789abcdef0123456789abcdef";
        let status = json!({
            "schema_version": 1,
            "protocol": "vxlan",
            "boot_id": uuid::Uuid::new_v4().to_string(),
            "runtime_id": nonce,
            "config_sha256": c.observer_hash().unwrap(),
            "worker_ready_after_bind": true,
            "event_loop_age_ms": 25,
            "receiver": {
                "bind_ip": c.bind_ip,
                "port": c.port,
                "source_port": c.source_port,
                "peer_ip": c.peer_ip,
                "peer_port": c.peer_port
            },
            "scenario": {"mode": "normal"},
            "vni": c.vni,
            "reply_inner_size": 42
        });
        assert!(status_matches(&status, &c, nonce).is_ok());
        for (key, value) in [
            ("runtime_id", json!("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")),
            ("worker_ready_after_bind", json!(false)),
            ("event_loop_age_ms", json!(2001)),
            ("vni", json!(1001)),
            ("reply_inner_size", json!(60)),
            ("boot_id", json!("not-a-uuid")),
        ] {
            let mut bad = status.clone();
            bad[key] = value;
            assert!(status_matches(&bad, &c, nonce).is_err(), "{key}");
        }
    }

    #[test]
    fn proc_udp_preflight_detects_both_unconnected_07_and_connected_01_conflicts() {
        // Port 4789 = 0x12B5, 127.0.0.1 = 0100007F, 0.0.0.0 = 00000000
        let own_only = "  sl  local_address rem_address st\n   0: 0100007F:12B5 00000000:0000 07\n";
        assert!(check_proc_udp_conflicts(own_only, "127.0.0.1", 4789, true).is_ok());
        assert!(check_proc_udp_conflicts(own_only, "127.0.0.1", 4789, false).is_err());

        let conflict_01 = "  sl  local_address rem_address st\n   0: 0100007F:12B5 00000000:0000 07\n   1: 0100007F:12B5 0200007F:12B5 01\n";
        assert!(check_proc_udp_conflicts(conflict_01, "127.0.0.1", 4789, true).is_err());

        let wildcard_01 =
            "  sl  local_address rem_address st\n   0: 00000000:12B5 0200007F:12B5 01\n";
        assert!(check_proc_udp_conflicts(wildcard_01, "127.0.0.1", 4789, false).is_err());

        let udp6_01 = "  sl  local_address rem_address st\n   0: 00000000000000000000000000000000:12B5 00000000000000000000000000000000:12B5 01\n";
        assert!(check_proc_udp6_conflicts(udp6_01, "127.0.0.1", 4789).is_err());
    }
}
