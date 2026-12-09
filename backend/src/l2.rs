//! Owned Ethernet dependencies and passive source identity. No ARP response is synthesized here.
use crate::{
    arp_client::{ArpClientConfig, Link, NETWORK_KIND, OBSERVER_PORT, RUNTIME_LABEL},
    docker,
};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
const KIND: &str = "io.protocol-target-lab.kind";
const NET_SCHEMA: &str = "io.protocol-target-lab.arp-client-network-schema";
pub const TEST_SOURCE: &str = "io.protocol-target-lab.test-source";
pub const PARENT_NONCE: &str = "io.protocol-target-lab.arp-client-parent-runtime-id";
fn network_name(deployment: &str, instance: &str) -> String {
    format!("plab-{}-{instance}-arp-l2", &deployment[..8])
}
fn bridge_name(deployment: &str, instance: &str) -> String {
    format!(
        "plarp{}",
        &format!(
            "{:x}",
            Sha256::digest(format!("{deployment}/{instance}").as_bytes())
        )[..10]
    )
}
fn network_valid(n: &Value, deployment: &str, instance: &str) -> bool {
    n["Name"] == network_name(deployment, instance)
        && n["Driver"] == "bridge"
        && n["Internal"] == true
        && n["EnableIPv6"] == false
        && n["Labels"][docker::OWNER] == deployment
        && n["Labels"][docker::INSTANCE] == instance
        && n["Labels"][KIND] == NETWORK_KIND
        && n["Labels"][NET_SCHEMA] == "1"
        && n["Labels"]["io.protocol-target-lab.managed"] == "true"
        && n["Options"]["com.docker.network.bridge.enable_icc"] == "true"
        && n["Options"]["com.docker.network.bridge.name"] == bridge_name(deployment, instance)
}
pub async fn network(deployment: &str, instance: &str) -> Result<Option<Value>> {
    let ids = docker::command(&[
        "network".into(),
        "ls".into(),
        "-q".into(),
        "--filter".into(),
        format!("label={}={deployment}", docker::OWNER),
        "--filter".into(),
        format!("label={}={instance}", docker::INSTANCE),
        "--filter".into(),
        format!("label={KIND}={NETWORK_KIND}"),
    ])
    .await?;
    let ids = ids.split_whitespace().collect::<Vec<_>>();
    if ids.len() > 1 {
        bail!("ambiguous owned ARP link networks; refusing automatic cleanup");
    }
    if let Some(id) = ids.first() {
        let rows: Vec<Value> =
            serde_json::from_str(&docker::cmd(&["network", "inspect", id]).await?)?;
        if rows.len() != 1 || !network_valid(&rows[0], deployment, instance) {
            bail!("owned ARP link network identity/configuration drift");
        }
        return Ok(rows.into_iter().next());
    }
    let name = network_name(deployment, instance);
    match docker::cmd(&["network", "inspect", &name]).await {
        Ok(_) => bail!("config.link: network name already belongs to an unrecognized resource"),
        Err(e) if e.to_string().contains("not found") || e.to_string().contains("No such") => {}
        Err(e) => return Err(e),
    }
    Ok(None)
}
fn net_id(n: &Value) -> Result<&str> {
    n["Id"].as_str().context("owned network ID missing")
}
async fn create_network(deployment: &str, instance: &str) -> Result<Value> {
    let args = vec![
        "network".into(),
        "create".into(),
        "--driver".into(),
        "bridge".into(),
        "--internal".into(),
        "--opt".into(),
        "com.docker.network.bridge.enable_icc=true".into(),
        "--opt".into(),
        format!(
            "com.docker.network.bridge.name={}",
            bridge_name(deployment, instance)
        ),
        "--label".into(),
        "io.protocol-target-lab.managed=true".into(),
        "--label".into(),
        format!("{}={deployment}", docker::OWNER),
        "--label".into(),
        format!("{}={instance}", docker::INSTANCE),
        "--label".into(),
        format!("{KIND}={NETWORK_KIND}"),
        "--label".into(),
        format!("{NET_SCHEMA}=1"),
        network_name(deployment, instance),
    ];
    docker::command(&args).await?;
    network(deployment, instance)
        .await?
        .context("created ARP network cannot be identified")
}
fn members(n: &Value) -> Result<&serde_json::Map<String, Value>> {
    n["Containers"]
        .as_object()
        .context("network endpoint listing missing")
}
async fn validate_members(
    n: &Value,
    source: Option<&Value>,
    c: &ArpClientConfig,
    deployment: &str,
    instance: &str,
) -> Result<()> {
    let source_id = source.and_then(|s| s["Id"].as_str());
    for (cid, endpoint) in members(n)? {
        if Some(cid.as_str()) == source_id {
            continue;
        }
        let rows: Vec<Value> = serde_json::from_str(&docker::cmd(&["inspect", cid]).await?)?;
        let Some(peer) = rows.first().filter(|_| rows.len() == 1) else {
            bail!("ARP network contains an unknown endpoint");
        };
        let labels = &peer["Config"]["Labels"];
        if source.is_none()
            || labels[docker::OWNER] != deployment
            || labels[docker::INSTANCE] != instance
            || labels["io.protocol-target-lab.test"] != "true"
            || labels[TEST_SOURCE].as_str() != source_id
            || labels[PARENT_NONCE].as_str()
                != source.and_then(|s| s["Config"]["Labels"][RUNTIME_LABEL].as_str())
            || peer["Image"] != source.unwrap()["Image"]
            || c.server_mac
                .as_deref()
                .is_none_or(|mac| endpoint["MacAddress"] != mac)
        {
            bail!(
                "config.link: foreign endpoint on owned ARP network; refusing to detach or remove it"
            );
        }
    }
    Ok(())
}
fn check_mac_conflicts(n: &Value, c: &ArpClientConfig, source: Option<&str>) -> Result<()> {
    let gateway_mac = std::fs::read_to_string(format!(
        "/sys/class/net/{}/address",
        n["Options"]["com.docker.network.bridge.name"]
            .as_str()
            .context("ARP bridge device missing")?
    ))
    .context("config.link: owned bridge actual MAC unavailable")?;
    let matches_role = |mac: &str| mac == c.source_mac || c.server_mac.as_deref() == Some(mac);
    if matches_role(gateway_mac.trim()) {
        bail!("config.mac: source/server MAC conflicts with owned bridge gateway MAC");
    }
    for (cid, e) in members(n)? {
        if Some(cid.as_str()) != source && e["MacAddress"].as_str().is_some_and(matches_role) {
            bail!("config.mac: role conflicts with an existing link endpoint");
        }
    }
    Ok(())
}
pub async fn cleanup_empty(deployment: &str, instance: &str, strict: bool) -> Result<()> {
    if let Some(n) = network(deployment, instance).await? {
        if !members(&n)?.is_empty() {
            if strict {
                bail!("owned ARP network still contains endpoints; preserving them");
            }
            return Ok(());
        }
        // Reinspect exact immutable ID and ownership immediately before removal.
        let rows: Vec<Value> =
            serde_json::from_str(&docker::cmd(&["network", "inspect", net_id(&n)?]).await?)?;
        if rows.len() != 1
            || !network_valid(&rows[0], deployment, instance)
            || !members(&rows[0])?.is_empty()
        {
            bail!("ARP dependency changed during cleanup");
        }
        docker::cmd(&["network", "rm", net_id(&n)?]).await?;
    }
    Ok(())
}
pub async fn cleanup_deployment(deployment: &str) -> Result<()> {
    let ids = docker::command(&[
        "network".into(),
        "ls".into(),
        "-q".into(),
        "--filter".into(),
        format!("label={}={deployment}", docker::OWNER),
        "--filter".into(),
        format!("label={KIND}={NETWORK_KIND}"),
    ])
    .await?;
    for id in ids.split_whitespace() {
        let rows: Vec<Value> =
            serde_json::from_str(&docker::cmd(&["network", "inspect", id]).await?)?;
        let instance = rows
            .first()
            .and_then(|n| n["Labels"][docker::INSTANCE].as_str())
            .context("ARP network workspace label missing")?;
        cleanup_empty(deployment, instance, true).await?;
    }
    Ok(())
}
pub fn runtime_id(v: &Value) -> Result<String> {
    let id = v["Config"]["Labels"][RUNTIME_LABEL]
        .as_str()
        .context("ARP runtime nonce missing")?;
    if id.len() != 32
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        bail!("invalid ARP runtime nonce");
    }
    let env = v["Config"]["Env"]
        .as_array()
        .context("ARP environment missing")?;
    if env
        .iter()
        .filter(|v| {
            v.as_str()
                .is_some_and(|s| s.starts_with("PLAB_RUNTIME_ID="))
        })
        .count()
        != 1
        || !env.iter().any(|v| v == &format!("PLAB_RUNTIME_ID={id}"))
    {
        bail!("ARP nonce label/environment mismatch");
    }
    Ok(id.into())
}
pub fn container_matches(v: &Value, c: &ArpClientConfig) -> bool {
    let empty = |v: &Value| v.is_null() || v.as_object().is_some_and(|m| m.is_empty());
    v["Config"]["User"] == "0:0"
        && v["HostConfig"]["Privileged"] == false
        && v["HostConfig"]["IpcMode"] == "private"
        && ["", "private"].contains(&v["HostConfig"]["PidMode"].as_str().unwrap_or("invalid"))
        && empty(&v["HostConfig"]["PortBindings"])
        && v["Mounts"].as_array().is_some_and(|a| a.is_empty())
        && v["HostConfig"]["Devices"]
            .as_array()
            .is_some_and(|a| a.is_empty())
        && v["HostConfig"]["CapDrop"] == json!(["ALL"])
        && [json!(["NET_RAW"]), json!(["CAP_NET_RAW"])].contains(&v["HostConfig"]["CapAdd"])
        && ["request", "response", "client", "control", "observer"]
            .iter()
            .all(|k| {
                v["Config"]["Labels"][format!("io.protocol-target-lab.arp-client-{k}-schema")]
                    == "1"
            })
        && runtime_id(v).is_ok()
        && if c.link.is_bridge() {
            v["NetworkSettings"]["Networks"]
                .as_object()
                .is_some_and(|nets| {
                    nets.len() == 1
                        && nets.values().all(|e| {
                            e["MacAddress"] == c.source_mac
                                && e["NetworkID"]
                                    .as_str()
                                    .is_some_and(|id| v["HostConfig"]["NetworkMode"] == id)
                        })
                })
        } else {
            v["HostConfig"]["NetworkMode"] == "host"
        }
}
async fn ip_rows(args: &[&str]) -> Result<Vec<Value>> {
    let out = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        tokio::process::Command::new("ip")
            .args(args)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context("interface inspection deadline")??;
    if !out.status.success() || out.stdout.len() > 1048576 {
        bail!("config.link: cannot inspect actual Ethernet interfaces; iproute2 required");
    }
    Ok(serde_json::from_slice(&out.stdout)?)
}
pub async fn interfaces() -> Result<Vec<Value>> {
    ip_rows(&["-j", "link", "show"]).await
}

pub async fn arp_interface_choices() -> Result<Vec<ArpInterfaceChoice>> {
    Ok(arp_choices(ip_rows(&["-j", "address", "show"]).await?))
}

#[derive(serde::Serialize)]
pub struct ArpInterfaceChoice {
    name: String,
    mac: String,
    ipv4: std::collections::BTreeSet<std::net::Ipv4Addr>,
    up: bool,
}

fn arp_choices(rows: Vec<Value>) -> Vec<ArpInterfaceChoice> {
    let mut choices = rows
        .iter()
        .filter_map(|row| {
            let name = row["ifname"].as_str()?;
            crate::arp_client::validate_interface_name(name).ok()?;
            let address = row["address"].as_str()?;
            if !ethernet(row, address) {
                return None;
            }
            let mac = crate::arp_client::normalized_mac(address).ok()?;
            let ipv4 = row["addr_info"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|entry| {
                    entry["family"] == "inet"
                        && entry["tentative"] != true
                        && entry["dadfailed"] != true
                })
                .filter_map(|entry| crate::arp_client::role_ip(entry["local"].as_str()?).ok())
                .collect();
            Some(ArpInterfaceChoice {
                name: name.into(),
                mac,
                ipv4,
                up: interface_up(row),
            })
        })
        .collect::<Vec<_>>();
    choices.sort_unstable_by(|a, b| b.up.cmp(&a.up).then_with(|| a.name.cmp(&b.name)));
    choices
}

fn interface_up(row: &Value) -> bool {
    row["flags"]
        .as_array()
        .is_some_and(|flags| flags.iter().any(|flag| flag == "UP"))
}

fn ethernet(v: &Value, mac: &str) -> bool {
    v["link_type"] == "ether"
        && v["address"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(mac))
        && v["ifindex"].as_u64().is_some_and(|n| n > 0)
}
pub async fn host_interface(c: &ArpClientConfig, peer: bool) -> Result<String> {
    let rows = interfaces().await?;
    if peer {
        let peer_mac = c.peer_mac()?;
        let matches = rows
            .iter()
            .filter(|v| ethernet(v, peer_mac))
            .collect::<Vec<_>>();
        if matches.len() != 1 || matches[0]["ifname"] == c.link.interface() {
            bail!(
                "config.test: inverse peer needs exactly one different actual Ethernet interface matching server_mac on this host; use same-image peer with explicit --interface on the configured counterpart"
            );
        }
        return Ok(matches[0]["ifname"]
            .as_str()
            .context("peer interface name missing")?
            .into());
    }
    let iface = rows
        .iter()
        .find(|v| v["ifname"] == c.link.interface())
        .context("config.link.interface: existing interface not found")?;
    if !ethernet(iface, &c.source_mac) {
        bail!("config.link.interface/source_mac: actual Ethernet interface/MAC mismatch");
    }
    if !interface_up(iface) {
        bail!("config.link.interface: interface is administratively down");
    }
    Ok(c.link.interface().into())
}
const SOCKET_PROBE: &str = r#"import os,sys,json,socket
want=json.loads(sys.argv[1]);name=want['interface'];base='/sys/class/net/'+name
ifindex=int(open(base+'/ifindex').read());hardware=int(open(base+'/type').read());mac=open(base+'/address').read().strip().lower()
if hardware!=1 or mac!=want['mac']:raise RuntimeError('ARP actual Ethernet interface/MAC mismatch')
inodes=set()
for entry in os.listdir('/proc/1/fd'):
 try:
  value=os.readlink('/proc/1/fd/'+entry)
  if value.startswith('socket:['):inodes.add(value[8:-1])
 except FileNotFoundError:pass
if len(inodes)>128:raise RuntimeError('ARP source FD budget exceeded')
packets=[]
with open('/proc/1/net/packet') as f:
 header=next(f).split()
 for count,line in enumerate(f):
  if count>100000:raise RuntimeError('ARP packet table budget exceeded')
  row=dict(zip(header,line.split()));inode=row.get('Inode')
  if inode in inodes and int(row.get('Iface','0'))==ifindex and int(row.get('Type','0'))==3 and int(row.get('Proto','0'),16)==3:packets.append(inode)
tcp=[]
with open('/proc/1/net/tcp') as f:
 next(f)
 for count,line in enumerate(f):
  if count>100000:raise RuntimeError('ARP TCP table budget exceeded')
  a=line.split()
  if len(a)<10 or a[9] not in inodes or a[3]!='0A':continue
  ip,port=a[1].split(':');ip=socket.inet_ntoa(bytes.fromhex(ip)[::-1])
  if ip==want['observer_ip'] and int(port,16)==want['observer_port']:tcp.append(a[9])
if len(packets)!=1 or len(tcp)!=1:raise RuntimeError('ARP exact source PID does not own unique packet and observer endpoints')
print(json.dumps(dict(interface=name,ifindex=ifindex,hardware_type=hardware,mac=mac,packet_inode=packets[0],observer_inode=tcp[0])))
"#;
async fn socket_identity(v: &Value, c: &ArpClientConfig) -> Result<Value> {
    if v["State"]["Pid"].as_u64().unwrap_or(0) == 0 {
        bail!("ARP source PID not running");
    }
    let want = json!({"interface":c.link.interface(),"mac":c.source_mac,"observer_ip":if c.link.is_bridge(){"0.0.0.0"}else{"127.0.0.1"},"observer_port":OBSERVER_PORT});
    let args = vec![
        "exec".into(),
        "--user".into(),
        "0:0".into(),
        docker::container_id(v)?,
        "python3".into(),
        "-I".into(),
        "-c".into(),
        SOCKET_PROBE.into(),
        want.to_string(),
    ];
    Ok(serde_json::from_str(
        &docker::command(&args)
            .await
            .context("ARP source kernel socket identity inspection failed")?,
    )?)
}
#[derive(Clone, Debug)]
pub struct SourceView {
    pub observer_host: String,
    pub network_id: Option<String>,
}
async fn source_view(
    v: &Value,
    c: &ArpClientConfig,
    deployment: &str,
    instance: &str,
) -> Result<SourceView> {
    if !container_matches(v, c) {
        bail!("ARP exact source container capability/network drift");
    }
    if c.link.is_bridge() {
        let n = network(deployment, instance)
            .await?
            .context("ARP owned network missing")?;
        validate_members(&n, Some(v), c, deployment, instance).await?;
        let entry = &v["NetworkSettings"]["Networks"][network_name(deployment, instance)];
        let id = net_id(&n)?;
        if entry["NetworkID"] != id || !members(&n)?.contains_key(&docker::container_id(v)?) {
            bail!("ARP source endpoint is not in its exact owned network");
        }
        let host = entry["IPAddress"]
            .as_str()
            .context("ARP private observer address missing")?;
        let ip: std::net::Ipv4Addr = host.parse()?;
        if ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast() {
            bail!("invalid ARP private observer address");
        }
        Ok(SourceView {
            observer_host: host.into(),
            network_id: Some(id.into()),
        })
    } else {
        host_interface(c, false).await?;
        Ok(SourceView {
            observer_host: "127.0.0.1".into(),
            network_id: None,
        })
    }
}
async fn status(host: &str) -> Result<Value> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(1))
        .build()?;
    let mut response = client
        .get(format!("http://{host}:{OBSERVER_PORT}/v1/status"))
        .send()
        .await?;
    if response.status() != 200 {
        bail!("ARP private observer returned {}", response.status());
    }
    let mut body = vec![];
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > 65536 {
            bail!("ARP observer exceeded64KiB");
        }
        body.extend_from_slice(&chunk);
    }
    Ok(serde_json::from_slice(&body)?)
}
fn status_matches(s: &Value, c: &ArpClientConfig, nonce: &str, sockets: &Value) -> Result<()> {
    if s["schema_version"] != 1
        || s["protocol"] != "arp-client"
        || s["runtime_id"] != nonce
        || s["config_sha256"] != c.observer_hash()
        || s["worker_ready_after_bind"] != true
        || s["event_loop_age_ms"].as_u64().is_none_or(|n| n > 2000)
        || s["link_mode"] != c.link.mode()
        || s["mode"] != c.mode.name()
        || s["request_scenario"] != c.request_scenario.mode()
        || s["interface"]["name"] != c.link.interface()
        || s["interface"]["ifindex"] != sockets["ifindex"]
        || s["interface"]["hardware_type"] != 1
        || s["interface"]["mac"] != c.source_mac
        || s["filter"]["attached"] != true
        || s["filter"]["name"] != "arp-rarp-ethertype-v1"
        || s["filter"]["instructions"] != json!(crate::arp_client::FILTER)
        || s["filter"]["sha256"] != crate::arp_client::FILTER_HASH
        || s["filter"]["packet_socket_inode"]
            .as_u64()
            .map(|n| n.to_string())
            .as_deref()
            != sockets["packet_inode"].as_str()
    {
        bail!(
            "ARP observer readiness, heartbeat, packet binding/filter or source identity mismatch"
        );
    }
    uuid::Uuid::parse_str(s["boot_id"].as_str().context("ARP boot identity missing")?)?;
    Ok(())
}
pub async fn snapshot(
    deployment: &str,
    instance: &str,
    source_id: &str,
    c: &ArpClientConfig,
) -> Result<Value> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
    let task = async {
        let config: crate::model::ProtocolConfig = c.clone().into();
        let before = docker::owned(deployment, Some(instance)).await?;
        if before.len() != 1
            || docker::container_id(&before[0])? != source_id
            || !docker::running(&before[0])
            || !docker::matches(&before[0], &config)
        {
            bail!("ARP target ownership/configuration changed");
        }
        let view = source_view(&before[0], c, deployment, instance).await?;
        let nonce = runtime_id(&before[0])?;
        let sockets = socket_identity(&before[0], c).await?;
        let sampled = tokio::time::Instant::now();
        let s = status(&view.observer_host).await?;
        status_matches(&s, c, &nonce, &sockets)?;
        if socket_identity(&before[0], c).await? != sockets {
            bail!("ARP packet/observer endpoints changed during state observation");
        }
        let after = docker::owned(deployment, Some(instance)).await?;
        if after.len() != 1
            || docker::container_id(&after[0])? != source_id
            || !docker::running(&after[0])
            || !docker::matches(&after[0], &config)
            || after[0]["State"]["Pid"] != before[0]["State"]["Pid"]
            || after[0]["State"]["StartedAt"] != before[0]["State"]["StartedAt"]
        {
            bail!("ARP source changed during observation");
        }
        let after_view = source_view(&after[0], c, deployment, instance).await?;
        if after_view.network_id != view.network_id
            || after_view.observer_host != view.observer_host
        {
            bail!("ARP link dependency changed during observation");
        }
        if s["event_loop_age_ms"]
            .as_u64()
            .unwrap_or(u64::MAX)
            .saturating_add(sampled.elapsed().as_millis() as u64)
            > 2000
        {
            bail!("ARP event-loop sample became stale during identity verification");
        }
        Ok::<_, anyhow::Error>(s)
    };
    let result = tokio::time::timeout_at(deadline, task)
        .await
        .context("ARP readiness exceeded absolute3-second deadline")??;
    if tokio::time::Instant::now() >= deadline {
        bail!("ARP readiness exceeded absolute3-second deadline");
    }
    Ok(result)
}
fn observer_publication_overlaps(ip: &str) -> bool {
    if ["", "0.0.0.0", "127.0.0.1"].contains(&ip) {
        return true;
    }
    ip.parse::<std::net::Ipv6Addr>().ok().is_some_and(|v| {
        v.is_unspecified()
            || v.to_ipv4_mapped()
                .is_some_and(|v| v.is_unspecified() || v == std::net::Ipv4Addr::LOCALHOST)
    })
}
pub async fn preflight(
    deployment: &str,
    instance: &str,
    c: &ArpClientConfig,
    old: Option<&ArpClientConfig>,
    source_id: Option<&str>,
) -> Result<()> {
    c.validate()?;
    let source = if let (Some(old), Some(cid)) = (old, source_id) {
        let rows: Vec<Value> = serde_json::from_str(&docker::cmd(&["inspect", cid]).await?)?;
        if rows.len() != 1
            || !docker::matches(&rows[0], &old.clone().into())
            || !docker::running(&rows[0])
            || rows[0]["Config"]["Labels"][docker::OWNER] != deployment
            || rows[0]["Config"]["Labels"][docker::INSTANCE] != instance
        {
            bail!("ARP old source identity changed before preflight");
        }
        socket_identity(&rows[0], old).await?;
        Some(rows[0].clone())
    } else {
        if old.is_some() {
            bail!("ARP existing source has no exact identity");
        }
        None
    };
    if let Some(n) = network(deployment, instance).await? {
        validate_members(&n, source.as_ref(), old.unwrap_or(c), deployment, instance).await?;
    }
    if c.link.is_bridge() {
        let previous = network(deployment, instance).await?;
        let created = previous.is_none();
        let n = if let Some(n) = previous {
            n
        } else {
            create_network(deployment, instance).await?
        };
        let check = async {
            validate_members(&n, source.as_ref(), old.unwrap_or(c), deployment, instance).await?;
            check_mac_conflicts(&n, c, source_id)?;
            Ok::<_, anyhow::Error>(())
        }
        .await;
        if check.is_err() && created {
            cleanup_empty(deployment, instance, true).await?;
        }
        return check;
    }
    host_interface(c, false).await?;
    let own_observer = old.is_some_and(|o| matches!(o.link, Link::HostInterface { .. }));
    if !own_observer {
        drop(
            std::net::TcpListener::bind(("127.0.0.1", OBSERVER_PORT))
                .context("config.link: ARP private observer port is unavailable")?,
        );
    }
    // Docker may hold a NAT publication without a host listening FD.
    let ids = docker::cmd(&["ps", "-q"]).await?;
    if !ids.trim().is_empty() {
        let mut args = vec!["inspect".into()];
        args.extend(ids.split_whitespace().map(str::to_owned));
        let rows: Vec<Value> = serde_json::from_str(&docker::command(&args).await?)?;
        for v in rows {
            if v["Id"].as_str() == source_id {
                continue;
            }
            if v["NetworkSettings"]["Ports"]
                .as_object()
                .is_some_and(|ports| {
                    ports.iter().any(|(k, bindings)| {
                        k.ends_with("/tcp")
                            && bindings.as_array().is_some_and(|bs| {
                                bs.iter().any(|b| {
                                    b["HostPort"].as_str().and_then(|p| p.parse::<u16>().ok())
                                        == Some(OBSERVER_PORT)
                                        && observer_publication_overlaps(
                                            b["HostIp"].as_str().unwrap_or(""),
                                        )
                                })
                            })
                    })
                })
            {
                bail!("config.link: ARP observer conflicts with a Docker publication");
            }
        }
    }
    Ok(())
}
pub async fn network_for_start(
    deployment: &str,
    instance: &str,
    c: &ArpClientConfig,
) -> Result<String> {
    if !c.link.is_bridge() {
        return Ok("host".into());
    }
    let n = if let Some(n) = network(deployment, instance).await? {
        n
    } else {
        create_network(deployment, instance).await?
    };
    validate_members(&n, None, c, deployment, instance).await?;
    check_mac_conflicts(&n, c, None)?;
    Ok(net_id(&n)?.into())
}
pub async fn client_preflight(
    deployment: &str,
    instance: &str,
    source_id: &str,
    c: &ArpClientConfig,
    method: &str,
) -> Result<(SourceView, String)> {
    c.test_budget(method)?;
    let rows = docker::owned(deployment, Some(instance)).await?;
    if rows.len() != 1 || docker::container_id(&rows[0])? != source_id {
        bail!("ARP source changed before inverse peer test");
    }
    let view = source_view(&rows[0], c, deployment, instance).await?;
    if c.link.is_bridge() {
        let n = network(deployment, instance)
            .await?
            .context("ARP owned network missing")?;
        check_mac_conflicts(&n, c, Some(source_id))?;
        let mut actual = vec![];
        for v in members(&n)?.values() {
            if let Some(s) = v["IPv4Address"].as_str() {
                actual.push(s.split('/').next().unwrap().to_string());
            }
        }
        if let Some(configs) = n["IPAM"]["Config"].as_array() {
            for x in configs {
                if let Some(gateway) = x["Gateway"].as_str() {
                    actual.push(gateway.into());
                }
            }
        }
        for ip in c.role_addresses()? {
            if actual.iter().any(|s| s == &ip.to_string()) {
                bail!(
                    "config.test: simulated role/modified TPA collides with an actual link endpoint/gateway; kernel responses cannot be filtered to manufacture silence"
                );
            }
        }
        Ok((view, "eth0".into()))
    } else {
        Ok((view, host_interface(c, true).await?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arp_choices_keep_usable_ethernet_names_and_distinct_ipv4_addresses() {
        let rows = json!([
            {"ifindex":1,"ifname":"lo","link_type":"loopback","address":"00:00:00:00:00:00"},
            {"ifindex":2,"ifname":"enp2s0","link_type":"ether","address":"02:AA:00:00:00:02",
                "flags":["UP"],"addr_info":[
                    {"family":"inet","local":"192.0.2.22","secondary":true},
                    {"family":"inet","local":"192.0.2.2"},
                    {"family":"inet","local":"192.0.2.2"},
                    {"family":"inet","local":"192.0.2.8","tentative":true},
                    {"family":"inet","local":"192.0.2.9","dadfailed":true},
                    {"family":"inet","local":"224.0.2.1"},
                    {"family":"inet6","local":"fe80::1"}
                ]},
            {"ifindex":3,"ifname":"enp3s0","link_type":"ether","address":"02:aa:00:00:00:03","flags":[]},
            {"ifindex":4,"ifname":"veth0","link_type":"ether","address":"02:aa:00:00:00:04","flags":["UP"]},
            {"ifindex":5,"ifname":".invalid","link_type":"ether","address":"02:aa:00:00:00:05"},
            {"ifindex":6,"ifname":"enp6s0","link_type":"ether","address":"ff:ff:ff:ff:ff:ff"}
        ]);
        let choices = arp_choices(serde_json::from_value(rows).unwrap());
        assert_eq!(
            serde_json::to_value(choices).unwrap(),
            json!([
                {"name":"enp2s0","mac":"02:aa:00:00:00:02","ipv4":["192.0.2.2","192.0.2.22"],"up":true},
                {"name":"veth0","mac":"02:aa:00:00:00:04","ipv4":[],"up":true},
                {"name":"enp3s0","mac":"02:aa:00:00:00:03","ipv4":[],"up":false}
            ])
        );
    }

    #[test]
    fn observer_conflicts_include_mapped_and_full_ipv6_wildcards() {
        for ip in [
            "",
            "0.0.0.0",
            "127.0.0.1",
            "::",
            "0:0:0:0:0:0:0:0",
            "::ffff:127.0.0.1",
            "::ffff:0.0.0.0",
        ] {
            assert!(observer_publication_overlaps(ip), "{ip}");
        }
        for ip in ["127.0.0.2", "192.0.2.1", "::1", "::ffff:192.0.2.1"] {
            assert!(!observer_publication_overlaps(ip), "{ip}");
        }
    }
}
