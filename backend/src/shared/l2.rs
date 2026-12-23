//! Cross-protocol Linux Layer-2 interface discovery, validation, and runtime helpers.
use crate::{docker, framework::Failure};
use anyhow::{Context, Result, bail};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    net::{Ipv4Addr, Ipv6Addr, TcpListener},
    time::Duration,
};

pub fn validate_interface_name(interface: &str) -> Result<()> {
    let name = interface.as_bytes();
    if name.is_empty()
        || name.len() > 15
        || !(name[0].is_ascii_alphanumeric() || name[0] == b'_')
        || !name
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
    {
        return Err(Failure::invalid_input(
            "config.link.interface: expected existing kernel interface name 1..15 ASCII bytes",
        ));
    }
    Ok(())
}

pub fn normalized_mac(value: &str) -> Result<String> {
    let octets = value.split(':').collect::<Vec<_>>();
    if octets.len() != 6
        || octets
            .iter()
            .any(|v| v.len() != 2 || !v.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(Failure::invalid_input(
            "config.mac: expected six two-hex colon-separated octets",
        ));
    }
    let bytes = octets
        .iter()
        .map(|v| u8::from_str_radix(v, 16))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| Failure::invalid_input("config.mac: invalid hexadecimal octet"))?;
    if bytes[0] & 1 != 0 || bytes.iter().all(|v| *v == 0) {
        return Err(Failure::invalid_input(
            "config.mac: nonzero unicast required",
        ));
    }
    Ok(value.to_ascii_lowercase())
}

pub fn canonical_unicast_ipv4(value: &str, field: &str) -> Result<Ipv4Addr> {
    let ip: Ipv4Addr = value
        .parse()
        .map_err(|_| Failure::invalid_input(format!("{field}: expected literal IPv4")))?;
    if ip.to_string() != value || ip.octets()[0] == 0 || ip.octets()[0] >= 224 || ip.is_broadcast()
    {
        return Err(Failure::invalid_input(format!(
            "{field}: canonical nonzero unicast IPv4 required"
        )));
    }
    Ok(ip)
}

pub fn role_ipv4(value: &str) -> Result<Ipv4Addr> {
    let ip: Ipv4Addr = value
        .parse()
        .map_err(|_| Failure::invalid_input("config.ipv4: expected dotted IPv4"))?;
    if ip.octets()[0] == 0 || ip.is_multicast() || ip.is_broadcast() {
        return Err(Failure::invalid_input(
            "config.ipv4: nonzero unicast role required",
        ));
    }
    Ok(ip)
}

pub async fn ip_rows(args: &[&str]) -> Result<Vec<Value>> {
    let out = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::process::Command::new("ip")
            .args(args)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context("interface inspection deadline")??;
    if !out.status.success() || out.stdout.len() > 1_048_576 {
        bail!("config.link: cannot inspect actual Ethernet interfaces; iproute2 required");
    }
    Ok(serde_json::from_slice(&out.stdout)?)
}

pub async fn link_rows() -> Result<Vec<Value>> {
    ip_rows(&["-j", "link", "show"]).await
}

pub async fn address_rows() -> Result<Vec<Value>> {
    ip_rows(&["-j", "address", "show"]).await
}

pub fn interface_up(row: &Value) -> bool {
    row["flags"]
        .as_array()
        .is_some_and(|flags| flags.iter().any(|flag| flag == "UP"))
}

pub fn is_ethernet_with_mac(row: &Value, mac: &str) -> bool {
    row["link_type"] == "ether"
        && row["address"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(mac))
        && row["ifindex"].as_u64().is_some_and(|n| n > 0)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EthernetInterfaceChoice {
    pub name: String,
    pub mac: String,
    pub ipv4: BTreeSet<Ipv4Addr>,
    pub up: bool,
}

pub async fn ethernet_interface_choices() -> Result<Vec<EthernetInterfaceChoice>> {
    Ok(parse_ethernet_interface_choices(address_rows().await?))
}

pub fn parse_ethernet_interface_choices(rows: Vec<Value>) -> Vec<EthernetInterfaceChoice> {
    let mut choices = rows
        .iter()
        .filter_map(|row| {
            let name = row["ifname"].as_str()?;
            validate_interface_name(name).ok()?;
            let address = row["address"].as_str()?;
            if !is_ethernet_with_mac(row, address) {
                return None;
            }
            let mac = normalized_mac(address).ok()?;
            let ipv4 = row["addr_info"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|entry| {
                    entry["family"] == "inet"
                        && entry["tentative"] != true
                        && entry["dadfailed"] != true
                })
                .filter_map(|entry| role_ipv4(entry["local"].as_str()?).ok())
                .collect();
            Some(EthernetInterfaceChoice {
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

pub fn observer_publication_overlaps(ip: &str) -> bool {
    if ["", "0.0.0.0", "127.0.0.1"].contains(&ip) {
        return true;
    }
    ip.parse::<Ipv6Addr>().ok().is_some_and(|v| {
        v.is_unspecified()
            || v.to_ipv4_mapped()
                .is_some_and(|v| v.is_unspecified() || v == Ipv4Addr::LOCALHOST)
    })
}

pub async fn check_observer_port_available(
    port: u16,
    exclude_container_id: Option<&str>,
    skip_local_bind: bool,
) -> Result<()> {
    if !skip_local_bind {
        drop(TcpListener::bind(("127.0.0.1", port)).map_err(|_| {
            Failure::conflict(format!(
                "config.link: private loopback observer port 127.0.0.1:{port} is unavailable"
            ))
        })?);
    }
    // Docker may hold a NAT publication without a host listening FD.
    let ids = docker::cmd(&["ps", "-q", "--no-trunc"]).await?;
    if !ids.trim().is_empty() {
        let mut args = vec!["inspect".into()];
        args.extend(ids.split_whitespace().map(str::to_owned));
        let rows: Vec<Value> = serde_json::from_str(&docker::command(&args).await?)?;
        for row in rows {
            if row["Id"].as_str() == exclude_container_id {
                continue;
            }
            if row["NetworkSettings"]["Ports"]
                .as_object()
                .is_some_and(|ports| {
                    ports.iter().any(|(k, bindings)| {
                        k.ends_with("/tcp")
                            && bindings.as_array().is_some_and(|bs| {
                                bs.iter().any(|b| {
                                    b["HostPort"].as_str().and_then(|p| p.parse::<u16>().ok())
                                        == Some(port)
                                        && observer_publication_overlaps(
                                            b["HostIp"].as_str().unwrap_or(""),
                                        )
                                })
                            })
                    })
                })
            {
                return Err(Failure::conflict(format!(
                    "config.link: private loopback observer port {port} conflicts with a Docker publication"
                )));
            }
        }
    }
    Ok(())
}

pub fn validate_runtime_nonce(container: &Value, label: &str) -> Result<String> {
    let id = container["Config"]["Labels"][label]
        .as_str()
        .context("runtime nonce missing")?;
    if id.len() != 32
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        bail!("invalid runtime nonce");
    }
    let env = container["Config"]["Env"]
        .as_array()
        .context("container environment missing")?;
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
        bail!("runtime nonce label/environment mismatch");
    }
    Ok(id.into())
}

pub fn bridge_gateway_mac(bridge_dev: &str) -> Result<String> {
    validate_interface_name(bridge_dev)?;
    let mac = std::fs::read_to_string(format!("/sys/class/net/{bridge_dev}/address"))
        .context("config.link: owned bridge actual MAC unavailable")?;
    Ok(mac.trim().to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ethernet_choices_keep_usable_names_and_distinct_ipv4_addresses() {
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
        let choices = parse_ethernet_interface_choices(serde_json::from_value(rows).unwrap());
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

    #[test]
    fn validates_mac_ipv4_and_interface_names() {
        assert_eq!(
            normalized_mac("02:AA:BB:CC:DD:10").unwrap(),
            "02:aa:bb:cc:dd:10"
        );
        for bad in [
            "00:00:00:00:00:00",
            "01:00:00:00:00:01",
            "ff:ff:ff:ff:ff:ff",
            "02:aa",
        ] {
            assert!(normalized_mac(bad).is_err(), "{bad}");
        }
        assert_eq!(
            role_ipv4("198.18.1.10").unwrap(),
            Ipv4Addr::new(198, 18, 1, 10)
        );
        for bad in [
            "0.0.0.0",
            "0.1.2.3",
            "224.0.0.1",
            "255.255.255.255",
            "not-an-ip",
        ] {
            assert!(role_ipv4(bad).is_err(), "{bad}");
        }
        assert!(validate_interface_name("eth0").is_ok());
        assert!(validate_interface_name("enp0s3.10-a").is_ok());
        for bad in ["", ".bad", "../eth0", "0123456789abcdef"] {
            assert!(validate_interface_name(bad).is_err(), "{bad}");
        }
    }
}
