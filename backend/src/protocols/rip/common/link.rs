//! Isolated dual-bridge Ethernet resources for RIPv1/RIPv2 routers (owned-data-l2).
use super::config::{
    BIRD_VERSION, NETWORK_KIND, RUNTIME_LABEL, RipCommonConfig, RipSpec, cidrs_overlap,
    image_schemas_match, parse_ipv4_cidr_loose, parse_subnet_cidr,
};
use crate::{
    docker,
    framework::Failure,
    shared::l2::{link_rows, validate_runtime_nonce},
    storage::Settings,
};
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

pub const TEST_SOURCE: &str = "io.protocol-target-lab.test-source";
pub const PARENT_NONCE: &str = "io.protocol-target-lab.rip-parent-runtime-id";
pub const RUN_TMPFS: &str = "rw,noexec,nosuid,nodev,size=4194304,mode=0700";
const KIND: &str = "io.protocol-target-lab.kind";

fn own_uid() -> Result<u32> {
    Ok(fs::metadata("/proc/self")?.uid())
}

fn trusted(path: &Path, directory: bool) -> Result<()> {
    let m = fs::symlink_metadata(path)?;
    if m.file_type().is_symlink()
        || m.uid() != own_uid()?
        || m.mode() & 0o077 != 0
        || (if directory {
            !m.is_dir()
        } else {
            !m.is_file() || m.nlink() != 1
        })
    {
        bail!("RIP trusted recovery path changed: {}", path.display());
    }
    Ok(())
}

fn state_dir(settings: &Settings, spec: &RipSpec) -> Result<PathBuf> {
    let data = &settings.data;
    for parent in data.ancestors() {
        if parent.as_os_str().is_empty() {
            continue;
        }
        if fs::symlink_metadata(parent)?.file_type().is_symlink() {
            bail!("RIP state path contains a symlink");
        }
    }
    let path = data.join(spec.tag);
    match fs::create_dir(&path) {
        Ok(()) => fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    trusted(&path, true)?;
    Ok(path)
}

fn receipt_path(settings: &Settings, spec: &RipSpec, instance: &str) -> Result<PathBuf> {
    if !crate::model::valid_instance_id(instance) {
        bail!("invalid RIP workspace identity");
    }
    Ok(state_dir(settings, spec)?.join(format!("{instance}.json")))
}

fn names(spec: &RipSpec, deployment: &str, instance: &str) -> (String, String, String, String) {
    let hash = format!(
        "{:x}",
        Sha256::digest(format!("{deployment}/{instance}/{}", spec.tag).as_bytes())
    );
    (
        format!("plab-{}-{instance}-{}-mgmt", &deployment[..8], spec.tag),
        format!("plab-{}-{instance}-{}-data", &deployment[..8], spec.tag),
        format!("{}{}", spec.mgmt_bridge_prefix, &hash[..10]),
        format!("{}{}", spec.data_bridge_prefix, &hash[..10]),
    )
}

fn valid_nonce(v: &Value) -> bool {
    v.as_str().is_some_and(|s| {
        s.len() == 32
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

fn load(
    settings: &Settings,
    spec: &RipSpec,
    deployment: &str,
    instance: &str,
) -> Result<Option<Value>> {
    let p = receipt_path(settings, spec, instance)?;
    let mut f = match OpenOptions::new().read(true).custom_flags(0x20000).open(&p) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    trusted(&p, false)?;
    let m = f.metadata()?;
    if m.len() > 65536 || m.ino() != fs::symlink_metadata(&p)?.ino() {
        bail!("RIP receipt size/inode changed");
    }
    let mut bytes = vec![];
    f.read_to_end(&mut bytes)?;
    let r: Value = serde_json::from_slice(&bytes)?;
    if r["schema_version"] != 1
        || r["tag"] != spec.tag
        || r["deployment"] != deployment
        || r["instance"] != instance
        || !valid_nonce(&r["nonce"])
    {
        bail!("RIP trusted receipt identity mismatch");
    }
    Ok(Some(r))
}

fn save(settings: &Settings, spec: &RipSpec, instance: &str, r: &Value) -> Result<()> {
    let p = receipt_path(settings, spec, instance)?;
    if p.exists() {
        trusted(&p, false)?;
    }
    let tmp = p.with_extension(format!("{}.tmp", uuid::Uuid::new_v4().simple()));
    let parent = p.parent().context("RIP receipt parent missing")?;
    let result = (|| {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(0x20000)
            .open(&tmp)?;
        f.write_all(&serde_json::to_vec(r)?)?;
        f.sync_all()?;
        fs::rename(&tmp, &p)?;
        fs::File::open(parent)?.sync_all()?;
        Ok::<_, anyhow::Error>(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

async fn inspect(kind: &str, id: &str) -> Result<Option<Value>> {
    match docker::cmd(&[kind, "inspect", id]).await {
        Ok(s) => {
            let mut v: Vec<Value> = serde_json::from_str(&s)?;
            if v.len() != 1 {
                bail!("ambiguous RIP resource inspection");
            }
            Ok(v.pop())
        }
        Err(e)
            if e.to_string().to_ascii_lowercase().contains("no such")
                || e.to_string().to_ascii_lowercase().contains("not found") =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

fn labels(spec: &RipSpec, deployment: &str, instance: &str, role: &str, nonce: &str) -> Value {
    json!({
        (docker::OWNER): deployment,
        (docker::INSTANCE): instance,
        "io.protocol-target-lab.managed": "true",
        (KIND): if role == "data" { NETWORK_KIND.to_owned() } else { format!("{}-{role}", spec.tag) },
        "io.protocol-target-lab.rip-resource-schema": "1",
        "io.protocol-target-lab.rip-owner-nonce": nonce
    })
}

fn net_fingerprint(n: &Value) -> Value {
    json!({
        "Id": n["Id"],
        "Name": n["Name"],
        "Created": n["Created"],
        "Driver": n["Driver"],
        "Internal": n["Internal"],
        "EnableIPv6": n["EnableIPv6"],
        "Labels": n["Labels"],
        "Options": n["Options"],
        "IPAM": n["IPAM"]
    })
}

fn data_net_subnet(n: &Value) -> Option<&str> {
    n["IPAM"]["Config"]
        .as_array()?
        .first()?
        .get("Subnet")?
        .as_str()
}

fn bridge_identity(name: &str) -> Result<Value> {
    let base = Path::new("/sys/class/net").join(name);
    if !base.join("bridge").is_dir() {
        bail!("RIP owned bridge missing");
    }
    Ok(json!({
        "name": name,
        "ifindex": fs::read_to_string(base.join("ifindex"))?.trim().parse::<u32>()?,
        "mac": fs::read_to_string(base.join("address"))?.trim(),
        "alias": fs::read_to_string(base.join("ifalias"))?.trim()
    }))
}

async fn check_subnet_overlap(
    subnet_cidr: &str,
    ignore_net_id: Option<&str>,
    ignore_bridge_name: Option<&str>,
) -> Result<()> {
    let target = parse_subnet_cidr(subnet_cidr)?;

    let raw_ids = docker::cmd(&["network", "ls", "--no-trunc", "-q"]).await?;
    let ids: Vec<String> = raw_ids
        .lines()
        .map(str::trim)
        .filter(|id| !id.is_empty() && ignore_net_id != Some(*id))
        .map(str::to_owned)
        .collect();
    if !ids.is_empty() {
        let mut args = vec!["network".to_owned(), "inspect".to_owned()];
        args.extend(ids);
        let inspected: Vec<Value> = serde_json::from_str(&docker::command(&args).await?)?;
        for net in inspected {
            let net_name = net["Name"].as_str().unwrap_or("<unknown>");
            if let Some(cfgs) = net["IPAM"]["Config"].as_array() {
                for cfg in cfgs {
                    if let Some(sub) = cfg["Subnet"].as_str()
                        && let Some((other_net, other_prefix)) = parse_ipv4_cidr_loose(sub)
                        && cidrs_overlap(target.network, target.prefix, other_net, other_prefix)
                    {
                        return Err(Failure::conflict(format!(
                            "RIP subnet_cidr {subnet_cidr} overlaps existing Docker network {net_name} ({sub})"
                        )));
                    }
                }
            }
        }
    }

    let out = tokio::process::Command::new("ip")
        .args(["-4", "-j", "route", "show"])
        .kill_on_drop(true)
        .output()
        .await?;
    if !out.status.success() {
        bail!(
            "RIP host route preflight failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let routes: Vec<Value> = serde_json::from_slice(&out.stdout)?;
    for route in routes {
        let Some(dst) = route["dst"].as_str() else {
            continue;
        };
        if dst == "default" || dst == "0.0.0.0/0" {
            continue;
        }
        let dev = route["dev"].as_str().unwrap_or("");
        if ignore_bridge_name.is_some_and(|b| b == dev) {
            continue;
        }
        if let Some((other_net, other_prefix)) = parse_ipv4_cidr_loose(dst)
            && other_prefix > 0
            && cidrs_overlap(target.network, target.prefix, other_net, other_prefix)
        {
            return Err(Failure::conflict(format!(
                "RIP subnet_cidr {subnet_cidr} overlaps existing host route {dst} on {dev}"
            )));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn create_net(
    settings: &Settings,
    spec: &RipSpec,
    instance: &str,
    r: &mut Value,
    role: &str,
    name: &str,
    bridge: &str,
    subnet_spec: Option<(&str, &str)>,
) -> Result<Value> {
    if inspect("network", name).await?.is_some()
        || Path::new("/sys/class/net").join(bridge).exists()
    {
        return Err(Failure::conflict(
            "RIP new network/bridge name already exists; refusing adoption",
        ));
    }
    let deployment = r["deployment"]
        .as_str()
        .context("RIP receipt deployment missing")?
        .to_owned();
    let nonce = r["nonce"]
        .as_str()
        .context("RIP receipt nonce missing")?
        .to_owned();
    let expected_labels = labels(spec, &deployment, instance, role, &nonce);
    let mut args = vec![
        "network".into(),
        "create".into(),
        "--driver".into(),
        "bridge".into(),
        "--internal".into(),
        "--opt".into(),
        "com.docker.network.bridge.enable_icc=true".into(),
        "--opt".into(),
        format!("com.docker.network.bridge.name={bridge}"),
    ];
    if let Some((subnet_cidr, gateway_ip)) = subnet_spec {
        args.extend([
            "--subnet".into(),
            subnet_cidr.into(),
            "--gateway".into(),
            gateway_ip.into(),
        ]);
    }
    for (k, v) in expected_labels.as_object().context("RIP labels object")? {
        args.extend([
            "--label".into(),
            format!("{k}={}", v.as_str().context("RIP label string")?),
        ]);
    }
    args.push(name.into());
    let id = docker::command(&args).await?.trim().to_owned();
    let n = inspect("network", &id)
        .await?
        .context("RIP created network vanished")?;
    if n["Name"] != name
        || n["Options"]["com.docker.network.bridge.name"] != bridge
        || n["Labels"] != expected_labels
    {
        bail!("RIP created network identity mismatch");
    }
    if let Some((subnet_cidr, gateway_ip)) = subnet_spec
        && (data_net_subnet(&n) != Some(subnet_cidr)
            || n["IPAM"]["Config"][0]["Gateway"] != gateway_ip)
    {
        bail!("RIP created data network IPAM mismatch");
    }
    let before = bridge_identity(bridge)?;
    if before["alias"] != "" {
        bail!("RIP fresh bridge already configured; preserving resource");
    }
    r[role] = json!({"network": net_fingerprint(&n), "bridge": before, "prepared": false});
    save(settings, spec, instance, r)?;
    let alias = format!("plab:{}:{deployment}:{nonce}", spec.tag);
    let out = tokio::process::Command::new("ip")
        .args(["link", "set", "dev", bridge, "alias", &alias])
        .kill_on_drop(true)
        .output()
        .await?;
    if !out.status.success() {
        bail!(
            "RIP cannot mark new owned bridge: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let after = bridge_identity(bridge)?;
    if after["ifindex"] != before["ifindex"]
        || after["mac"] != before["mac"]
        || after["alias"] != alias
    {
        bail!("RIP owned bridge preparation readback mismatch");
    }
    r[role]["bridge"] = after;
    r[role]["prepared"] = true.into();
    save(settings, spec, instance, r)?;
    Ok(n)
}

async fn checked_net(r: &Value, role: &str) -> Result<Option<Value>> {
    if r[role].is_null() {
        return Ok(None);
    }
    if r[role]["prepared"] != true {
        bail!("RIP bridge preparation incomplete; retaining recovery receipt");
    }
    let wanted = &r[role]["network"];
    let n = inspect(
        "network",
        wanted["Id"].as_str().context("RIP network ID missing")?,
    )
    .await?
    .context("RIP receipt network disappeared")?;
    let bridge = r[role]["bridge"]["name"]
        .as_str()
        .context("RIP bridge name missing")?;
    if net_fingerprint(&n) != *wanted || bridge_identity(bridge)? != r[role]["bridge"] {
        bail!("RIP owned network/bridge changed; refusing mutation");
    }
    Ok(Some(n))
}

async fn ensure_receipt(
    settings: &Settings,
    spec: &RipSpec,
    deployment: &str,
    instance: &str,
) -> Result<Value> {
    if let Some(r) = load(settings, spec, deployment, instance)? {
        Ok(r)
    } else {
        let r = json!({
            "schema_version": 1,
            "tag": spec.tag,
            "deployment": deployment,
            "instance": instance,
            "nonce": uuid::Uuid::new_v4().simple().to_string(),
            "management": null,
            "data": null
        });
        save(settings, spec, instance, &r)?;
        Ok(r)
    }
}

fn members(n: &Value) -> Result<&serde_json::Map<String, Value>> {
    n["Containers"]
        .as_object()
        .context("RIP network endpoints unavailable")
}

fn endpoint_ipv4(entry: &Value) -> Option<&str> {
    entry["IPv4Address"]
        .as_str()
        .and_then(|cidr| cidr.split('/').next())
        .filter(|s| !s.is_empty())
}

fn data_conflicts(
    n: &Value,
    c: &RipCommonConfig,
    source: Option<&str>,
    check_peer_ip: bool,
) -> Result<()> {
    for (cid, e) in members(n)? {
        if Some(cid.as_str()) == source {
            continue;
        }
        if endpoint_ipv4(e) == Some(c.router_ip.as_str()) {
            return Err(Failure::conflict(format!(
                "RIP router_ip {} conflicts with an existing endpoint on data network",
                c.router_ip
            )));
        }
        if check_peer_ip && endpoint_ipv4(e) == Some(c.peer_ip.as_str()) {
            return Err(Failure::conflict(format!(
                "RIP peer_ip {} conflicts with an existing endpoint on data network",
                c.peer_ip
            )));
        }
    }
    Ok(())
}

async fn management_members(
    n: &Value,
    source: Option<&Value>,
    deployment: &str,
    instance: &str,
) -> Result<()> {
    for (cid, _) in members(n)? {
        if source.is_some_and(|s| s["Id"] == *cid) {
            continue;
        }
        let p = inspect("container", cid)
            .await?
            .context("RIP management endpoint disappeared")?;
        let l = &p["Config"]["Labels"];
        let Some(src) = source else {
            return Err(Failure::conflict(
                "RIP management network contains an unrecognized endpoint; preserving it",
            ));
        };
        if l[docker::OWNER] != deployment
            || l[docker::INSTANCE] != instance
            || l["io.protocol-target-lab.test"] != "true"
            || l[TEST_SOURCE] != src["Id"]
            || l[PARENT_NONCE] != src["Config"]["Labels"][RUNTIME_LABEL]
            || p["Image"] != src["Image"]
        {
            return Err(Failure::conflict(
                "RIP management network contains an unrecognized endpoint; preserving it",
            ));
        }
    }
    Ok(())
}

pub async fn preflight(
    spec: &RipSpec,
    settings: &Settings,
    deployment: &str,
    instance: &str,
    c: &RipCommonConfig,
    old: Option<&RipCommonConfig>,
    source_id: Option<&str>,
) -> Result<()> {
    c.validate(spec)?;
    let (mgmt_name, data_name, mbridge, dbridge) = names(spec, deployment, instance);
    let r = load(settings, spec, deployment, instance)?;

    let source = if let Some(cid) = source_id {
        let v = inspect("container", cid)
            .await?
            .context("RIP previous container vanished")?;
        if v["Config"]["Labels"][docker::OWNER] != deployment
            || v["Config"]["Labels"][docker::INSTANCE] != instance
            || old.is_some_and(|o| !docker::matches(&v, &(spec.into_protocol)(o.clone())))
        {
            bail!("RIP previous source ownership changed");
        }
        Some(v)
    } else {
        None
    };

    if let Some(ref receipt) = r {
        if let Some(mgmt) = checked_net(receipt, "management").await? {
            management_members(&mgmt, source.as_ref(), deployment, instance).await?;
        }
        if let Some(data) = checked_net(receipt, "data").await? {
            if data_net_subnet(&data) == Some(c.subnet_cidr.as_str()) {
                data_conflicts(&data, c, source_id, false)?;
            } else {
                let has_external = members(&data)?
                    .keys()
                    .any(|cid| Some(cid.as_str()) != source_id);
                if has_external {
                    return Err(Failure::conflict(
                        "Cannot change RIP subnet_cidr while external containers remain attached to the existing data network",
                    ));
                }
                check_subnet_overlap(
                    &c.subnet_cidr,
                    data["Id"].as_str(),
                    receipt["data"]["bridge"]["name"].as_str(),
                )
                .await?;
            }
            return Ok(());
        }
    }

    if inspect("network", &mgmt_name).await?.is_some()
        && r.as_ref().is_none_or(|x| x["management"].is_null())
    {
        return Err(Failure::conflict(
            "RIP management network name already exists; refusing adoption",
        ));
    }
    if Path::new("/sys/class/net").join(&mbridge).exists()
        && r.as_ref().is_none_or(|x| x["management"].is_null())
    {
        return Err(Failure::conflict(
            "RIP management bridge name already exists; refusing adoption",
        ));
    }
    if inspect("network", &data_name).await?.is_some()
        || Path::new("/sys/class/net").join(&dbridge).exists()
    {
        return Err(Failure::conflict(
            "RIP data network/bridge name already exists; refusing adoption",
        ));
    }
    check_subnet_overlap(&c.subnet_cidr, None, None).await?;
    Ok(())
}

pub struct PreparedResources {
    pub management_id: String,
    pub data_id: String,
}

pub async fn prepare_for_start(
    spec: &RipSpec,
    settings: &Settings,
    deployment: &str,
    instance: &str,
    c: &RipCommonConfig,
) -> Result<PreparedResources> {
    c.validate(spec)?;
    let gateway_ip = c.gateway_ip()?;
    let (mgmt_name, data_name, mbridge, dbridge) = names(spec, deployment, instance);
    let mut r = ensure_receipt(settings, spec, deployment, instance).await?;

    let mgmt = if r["management"].is_null() {
        create_net(
            settings,
            spec,
            instance,
            &mut r,
            "management",
            &mgmt_name,
            &mbridge,
            None,
        )
        .await?
    } else {
        checked_net(&r, "management")
            .await?
            .context("RIP management network missing")?
    };
    management_members(&mgmt, None, deployment, instance).await?;

    if !r["data"].is_null() {
        let existing = checked_net(&r, "data")
            .await?
            .context("RIP data network missing")?;
        if data_net_subnet(&existing) != Some(c.subnet_cidr.as_str()) {
            if !members(&existing)?.is_empty() {
                return Err(Failure::conflict(
                    "Cannot recreate RIP data network with new subnet_cidr while external endpoints remain attached",
                ));
            }
            let old_id = existing["Id"]
                .as_str()
                .context("RIP old data network ID missing")?;
            docker::cmd(&["network", "rm", old_id]).await?;
            r["data"] = Value::Null;
            save(settings, spec, instance, &r)?;
        }
    }

    let data = if r["data"].is_null() {
        check_subnet_overlap(&c.subnet_cidr, None, None).await?;
        create_net(
            settings,
            spec,
            instance,
            &mut r,
            "data",
            &data_name,
            &dbridge,
            Some((&c.subnet_cidr, &gateway_ip)),
        )
        .await?
    } else {
        checked_net(&r, "data")
            .await?
            .context("RIP data network missing")?
    };
    data_conflicts(&data, c, None, false)?;

    Ok(PreparedResources {
        management_id: mgmt["Id"]
            .as_str()
            .context("RIP management network ID missing")?
            .into(),
        data_id: data["Id"]
            .as_str()
            .context("RIP data network ID missing")?
            .into(),
    })
}

pub fn runtime_id(v: &Value) -> Result<String> {
    validate_runtime_nonce(v, RUNTIME_LABEL)
}

pub fn container_matches(v: &Value, c: &RipCommonConfig) -> bool {
    let empty = |x: &Value| x.is_null() || x.as_object().is_some_and(|m| m.is_empty());
    let caps = v["HostConfig"]["CapAdd"].as_array().map(|a| {
        a.iter()
            .filter_map(|x| x.as_str())
            .map(|s| s.trim_start_matches("CAP_"))
            .collect::<std::collections::BTreeSet<_>>()
    });
    let l = &v["Config"]["Labels"];
    let Some(d) = l[docker::OWNER].as_str() else {
        return false;
    };
    let Some(i) = l[docker::INSTANCE].as_str() else {
        return false;
    };
    if uuid::Uuid::parse_str(d).is_err() || !crate::model::valid_instance_id(i) {
        return false;
    }
    v["Config"]["User"] == "0:0"
        && v["HostConfig"]["Privileged"] == false
        && v["HostConfig"]["ReadonlyRootfs"] == true
        && v["HostConfig"]["Tmpfs"] == json!({"/run/protocol-target-lab": RUN_TMPFS})
        && v["HostConfig"]["IpcMode"] == "private"
        && ["", "private"].contains(&v["HostConfig"]["PidMode"].as_str().unwrap_or("?"))
        && empty(&v["HostConfig"]["PortBindings"])
        && v["HostConfig"]["Devices"]
            .as_array()
            .is_some_and(|a| a.is_empty())
        && v["HostConfig"]["CapDrop"] == json!(["ALL"])
        && caps == Some(["NET_BIND_SERVICE", "NET_RAW"].into_iter().collect())
        && image_schemas_match(l)
        && runtime_id(v).is_ok()
        && v["NetworkSettings"]["Networks"]
            .as_object()
            .is_some_and(|n| {
                n.len() == 2 && n.values().filter(|e| e["IPAddress"] == c.router_ip).count() == 1
            })
}

pub async fn cleanup_empty(
    spec: &RipSpec,
    settings: &Settings,
    deployment: &str,
    instance: &str,
    strict: bool,
) -> Result<()> {
    let Some(mut r) = load(settings, spec, deployment, instance)? else {
        return Ok(());
    };
    let mut pending = vec![];
    for role in ["management", "data"] {
        if let Some(n) = checked_net(&r, role).await? {
            if !members(&n)?.is_empty() {
                pending.push(role);
                continue;
            }
            let Some(fresh) = checked_net(&r, role).await? else {
                continue;
            };
            if !members(&fresh)?.is_empty() {
                pending.push(role);
                continue;
            }
            let net_id = n["Id"].as_str().context("RIP network ID missing")?;
            docker::cmd(&["network", "rm", net_id]).await?;
            r[role] = Value::Null;
            save(settings, spec, instance, &r)?;
        }
    }
    if strict && !pending.is_empty() {
        bail!(
            "{} stopped; external endpoints remain on {}; networks retained, cleanup pending",
            spec.display_name,
            pending.join(",")
        );
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct SourceView {
    pub observer_host: String,
    pub management_id: String,
    pub data_id: String,
    pub access: Value,
}

async fn source_view(
    spec: &RipSpec,
    settings: &Settings,
    deployment: &str,
    instance: &str,
    v: &Value,
    c: &RipCommonConfig,
    status: Option<&Value>,
) -> Result<SourceView> {
    if !container_matches(v, c) {
        bail!("RIP source capability/network identity drift");
    }
    let r = load(settings, spec, deployment, instance)?
        .context("RIP trusted recovery receipt missing")?;
    let mgmt = checked_net(&r, "management")
        .await?
        .context("RIP management network missing")?;
    let data = checked_net(&r, "data")
        .await?
        .context("RIP data network missing")?;
    if data_net_subnet(&data) != Some(c.subnet_cidr.as_str()) {
        bail!("RIP data network subnet differs from applied config");
    }
    let cid = docker::container_id(v)?;
    management_members(&mgmt, Some(v), deployment, instance).await?;
    data_conflicts(&data, c, Some(cid.as_str()), false)?;
    let mut endpoints = vec![];
    for n in [&mgmt, &data] {
        let name = n["Name"].as_str().context("RIP network name missing")?;
        let e = &v["NetworkSettings"]["Networks"][name];
        let m = &n["Containers"][&cid];
        if e["NetworkID"] != n["Id"]
            || e["EndpointID"].as_str().is_none_or(|s| s.len() != 64)
            || e["EndpointID"] != m["EndpointID"]
            || e["MacAddress"] != m["MacAddress"]
        {
            bail!("RIP exact source network endpoint mismatch");
        }
        endpoints.push(e.clone());
    }
    let net_mode = &v["HostConfig"]["NetworkMode"];
    if endpoints[1]["IPAddress"] != c.router_ip
        || (*net_mode != mgmt["Id"] && *net_mode != mgmt["Name"])
    {
        bail!("RIP source data IP or management network mode changed");
    }
    let host = endpoints[0]["IPAddress"]
        .as_str()
        .context("RIP management IP missing")?
        .to_owned();
    let ip: std::net::Ipv4Addr = host.parse()?;
    if ip.is_unspecified() || ip.is_multicast() || ip.is_broadcast() {
        bail!("RIP invalid management observer IP");
    }
    let mut access = json!({
        "available": false,
        "reason": "RIP runtime observation pending",
        "data_network": {
            "id": data["Id"],
            "name": data["Name"],
            "subnet_cidr": c.subnet_cidr,
            "gateway_ip": c.gateway_ip()?,
            "bridge": r["data"]["bridge"]
        },
        "management_network": {"id": mgmt["Id"], "name": mgmt["Name"]},
        "source_container_id": v["Id"],
        "source_endpoint_id": endpoints[1]["EndpointID"],
        "owner_nonce": r["nonce"]
    });
    if let Some(s) = status {
        let index = s["interfaces"]["data"]["iflink"]
            .as_u64()
            .context("RIP data interface host iflink missing")?;
        let child = s["interfaces"]["data"]["ifindex"]
            .as_u64()
            .context("RIP data interface ifindex missing")?;
        let matches = link_rows()
            .await?
            .into_iter()
            .filter(|i| i["ifindex"] == index)
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            bail!("RIP exact source host veth missing");
        }
        let i = &matches[0];
        let name = i["ifname"].as_str().context("RIP host veth name missing")?;
        let base = Path::new("/sys/class/net").join(name);
        let iflink = fs::read_to_string(base.join("iflink"))?
            .trim()
            .parse::<u64>()?;
        let master = fs::read_link(base.join("master"))?;
        let master_name = master
            .file_name()
            .and_then(|s| s.to_str())
            .context("RIP host veth bridge master missing")?;
        let expected_bridge = r["data"]["bridge"]["name"]
            .as_str()
            .context("RIP data bridge name missing")?;
        if iflink != child || master_name != expected_bridge || i["link_type"] != "ether" {
            bail!("RIP host veth peer/master binding changed");
        }
        access["host_veth"] = json!({
            "name": name,
            "ifindex": index,
            "mac": i["address"],
            "iflink": iflink,
            "master_ifindex": r["data"]["bridge"]["ifindex"]
        });
        access["available"] = true.into();
        if let Some(map) = access.as_object_mut() {
            map.remove("reason");
        }
    }
    Ok(SourceView {
        observer_host: host,
        management_id: mgmt["Id"]
            .as_str()
            .context("RIP management network ID missing")?
            .into(),
        data_id: data["Id"]
            .as_str()
            .context("RIP data network ID missing")?
            .into(),
        access,
    })
}

async fn status(host: &str, observer_port: u16) -> Result<Value> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(1))
        .build()?;
    let mut response = client
        .get(format!("http://{host}:{observer_port}/v1/status"))
        .send()
        .await?;
    if response.status() != 200 {
        bail!("RIP private observer returned {}", response.status());
    }
    let mut body = vec![];
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > 65536 {
            bail!("RIP observer exceeded 64 KiB");
        }
        body.extend_from_slice(&chunk);
    }
    Ok(serde_json::from_slice(&body)?)
}

fn status_matches(
    spec: &RipSpec,
    s: &Value,
    v: &Value,
    c: &RipCommonConfig,
    view: &SourceView,
) -> Result<()> {
    if s["schema_version"] != 1
        || s["protocol"] != "rip"
        || s["rip_version"] != spec.rip_version
        || s["runtime_id"] != runtime_id(v)?
        || s["config_sha256"] != c.observer_hash(spec)?
        || s["worker_ready_after_bind"] != true
        || s["event_loop_age_ms"].as_u64().is_none_or(|a| a > 2000)
        || s["bird"]["ready"] != true
        || s["bird"]["running"] != true
        || s["bird"]["version"] != BIRD_VERSION
        || s["bird"]["rip_version"] != spec.rip_version
        || s["bird"]["router_ip"] != c.router_ip
        || s["bird"]["subnet_cidr"] != c.subnet_cidr
        || s["bird"]["pid"].as_u64().is_none_or(|p| p == 0)
    {
        bail!("RIP daemon/observer identity or readiness mismatch");
    }
    uuid::Uuid::parse_str(s["boot_id"].as_str().context("RIP boot UUID missing")?)?;
    if s["interfaces"]["data"]["ipv4"] != c.router_ip
        || s["interfaces"]["management"]["ipv4"] != view.observer_host
    {
        bail!("RIP data/management interface mismatch");
    }
    Ok(())
}

pub async fn snapshot(
    spec: &RipSpec,
    settings: &Settings,
    deployment: &str,
    instance: &str,
    source_id: &str,
    c: &RipCommonConfig,
) -> Result<Value> {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    tokio::time::timeout_at(deadline, async {
        let expected = (spec.into_protocol)(c.clone());
        let before = docker::owned(deployment, Some(instance)).await?;
        if before.len() != 1
            || docker::container_id(&before[0])? != source_id
            || !docker::running(&before[0])
            || !docker::matches(&before[0], &expected)
        {
            bail!("RIP source ownership/configuration changed");
        }
        let view = source_view(spec, settings, deployment, instance, &before[0], c, None).await?;
        let mut s = status(&view.observer_host, spec.observer_port).await?;
        let sampled = tokio::time::Instant::now();
        status_matches(spec, &s, &before[0], c, &view)?;
        let full = source_view(
            spec,
            settings,
            deployment,
            instance,
            &before[0],
            c,
            Some(&s),
        )
        .await?;
        let after = docker::owned(deployment, Some(instance)).await?;
        if after.len() != 1
            || after[0]["Id"] != before[0]["Id"]
            || after[0]["Image"] != before[0]["Image"]
            || after[0]["State"]["Pid"] != before[0]["State"]["Pid"]
            || after[0]["State"]["StartedAt"] != before[0]["State"]["StartedAt"]
            || !docker::running(&after[0])
            || !docker::matches(&after[0], &expected)
        {
            bail!("RIP source container changed during observation");
        }
        let elapsed_ms = sampled.elapsed().as_millis() as u64;
        if s["event_loop_age_ms"]
            .as_u64()
            .unwrap_or(u64::MAX)
            .saturating_add(elapsed_ms)
            > 2000
        {
            bail!("RIP sample became stale during verification");
        }
        s["backend_verified"] = json!({
            "source_container_id": source_id,
            "source_pid": before[0]["State"]["Pid"],
            "source_started_at": before[0]["State"]["StartedAt"],
            "source_image": before[0]["Image"],
            "access": full.access
        });
        Ok::<_, anyhow::Error>(s)
    })
    .await
    .context("RIP readiness exceeded absolute 3-second deadline")?
}

pub async fn client_preflight(
    spec: &RipSpec,
    settings: &Settings,
    deployment: &str,
    instance: &str,
    source_id: &str,
    c: &RipCommonConfig,
) -> Result<SourceView> {
    c.validate(spec)?;
    let before = docker::owned(deployment, Some(instance)).await?;
    if before.len() != 1
        || docker::container_id(&before[0])? != source_id
        || !docker::running(&before[0])
    {
        bail!("RIP source changed before peer verification");
    }
    let view = source_view(spec, settings, deployment, instance, &before[0], c, None).await?;
    let r = load(settings, spec, deployment, instance)?
        .context("RIP trusted recovery receipt missing")?;
    let data = checked_net(&r, "data")
        .await?
        .context("RIP data network missing")?;
    data_conflicts(&data, c, Some(source_id), true)?;
    Ok(view)
}

pub async fn connection_access(
    spec: &RipSpec,
    settings: &Settings,
    deployment: &str,
    instance: &str,
    source_id: Option<&str>,
    c: &RipCommonConfig,
) -> Value {
    let Some(cid) = source_id else {
        return json!({"available": false, "reason": "workspace is not running"});
    };
    match snapshot(spec, settings, deployment, instance, cid, c).await {
        Ok(s) => s["backend_verified"]["access"].clone(),
        Err(e) => json!({"available": false, "reason": format!("{e:#}")}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_config() -> RipCommonConfig {
        RipCommonConfig {
            subnet_cidr: "10.240.51.0/24".into(),
            router_ip: "10.240.51.2".into(),
            peer_ip: "10.240.51.3".into(),
            router_id: "10.240.51.2".into(),
            update_time: 5,
            timeout_time: 30,
            advertised_routes: vec!["192.168.101.0/24".into()],
            auth_mode: String::new(),
            auth_password: String::new(),
        }
    }

    #[test]
    fn container_matches_enforces_minimal_caps_and_isolation() {
        let c = sample_config();
        let deployment = "11111111-2222-3333-4444-555555555555";
        let nonce = "0123456789abcdef0123456789abcdef";
        let valid = json!({
            "Config": {
                "User": "0:0",
                "Env": [format!("PLAB_RUNTIME_ID={nonce}")],
                "Labels": {
                    (docker::OWNER): deployment,
                    (docker::INSTANCE): "rip-test",
                    (RUNTIME_LABEL): nonce,
                    "io.protocol-target-lab.rip-response-schema": "1",
                    "io.protocol-target-lab.rip-client-schema": "1",
                    "io.protocol-target-lab.rip-observer-schema": "1",
                    "io.protocol-target-lab.bird-version": BIRD_VERSION
                }
            },
            "HostConfig": {
                "Privileged": false,
                "ReadonlyRootfs": true,
                "Tmpfs": {"/run/protocol-target-lab": RUN_TMPFS},
                "IpcMode": "private",
                "PidMode": "",
                "PortBindings": {},
                "Devices": [],
                "CapDrop": ["ALL"],
                "CapAdd": ["NET_BIND_SERVICE", "NET_RAW"]
            },
            "NetworkSettings": {
                "Networks": {
                    "mgmt": {"IPAddress": "172.26.0.2"},
                    "data": {"IPAddress": c.router_ip}
                }
            }
        });
        assert!(container_matches(&valid, &c));

        let mut priv_bad = valid.clone();
        priv_bad["HostConfig"]["Privileged"] = json!(true);
        assert!(!container_matches(&priv_bad, &c));

        let mut net_admin_bad = valid.clone();
        net_admin_bad["HostConfig"]["CapAdd"] = json!(["NET_BIND_SERVICE", "NET_RAW", "NET_ADMIN"]);
        assert!(!container_matches(&net_admin_bad, &c));

        let mut pid_bad = valid.clone();
        pid_bad["HostConfig"]["PidMode"] = json!("host");
        assert!(!container_matches(&pid_bad, &c));

        let mut ip_bad = valid.clone();
        ip_bad["NetworkSettings"]["Networks"]["data"]["IPAddress"] = json!("10.240.51.99");
        assert!(!container_matches(&ip_bad, &c));
    }
}
