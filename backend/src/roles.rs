use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Service,
    Client,
    Peer,
}

#[derive(Clone, Copy)]
pub struct Entry {
    pub id: &'static str,
    pub protocol: &'static str,
    pub role: Kind,
    pub name: &'static str,
    pub asset: Option<&'static str>,
}

const fn worker(asset: &'static str, id: &'static str, name: &'static str, role: Kind) -> Entry {
    Entry {
        id,
        protocol: asset,
        role,
        name,
        asset: Some(asset),
    }
}

const fn service(asset: &'static str, id: &'static str, name: &'static str) -> Entry {
    worker(asset, id, name, Kind::Service)
}

pub const WORKERS: [Entry; 17] = [
    service("http", "http-server", "HTTP Server"),
    service("dns", "dns-server", "DNS Server"),
    service("mqtt", "mqtt-broker", "MQTT Broker"),
    service("telnet", "telnet-server", "Telnet Server"),
    service("iec104", "iec104-server", "IEC 104 Server"),
    service("mqtt-sn", "mqtt-sn-gateway", "MQTT-SN Gateway"),
    service("rtp", "rtp-receiver", "RTP Receiver"),
    service("rtcp", "rtcp-receiver", "RTCP Receiver"),
    service("dlt645", "dlt645-meter", "DL/T645 Meter"),
    service("iec101", "iec101-slave", "IEC 101 Slave"),
    worker("bfd", "bfd-peer", "BFD Peer", Kind::Peer),
    service("vxlan", "vxlan-arp-responder", "VXLAN ARP Responder"),
    Entry {
        id: "arp-client",
        protocol: "arp",
        role: Kind::Client,
        name: "ARP Client",
        asset: Some("arp-client"),
    },
    service(
        "custom-ethernet",
        "custom-ethernet-responder",
        "Custom Ethernet Responder",
    ),
    service("igmp", "igmp-member", "IGMP Member"),
    service(
        "mpls",
        "mpls-icmp-echo-responder",
        "MPLS ICMP Echo Responder",
    ),
    service("profinet", "profinet-target", "PROFINET DCP/PTCP Target"),
];

pub const HTTP_CLIENT: Entry = Entry {
    id: "http-client",
    protocol: "http",
    role: Kind::Client,
    name: "HTTP Client",
    asset: None,
};

pub fn by_id(id: &str) -> Option<&'static Entry> {
    WORKERS
        .iter()
        .chain(std::iter::once(&HTTP_CLIENT))
        .find(|entry| entry.id == id)
}

pub fn by_asset(asset: &str) -> &'static Entry {
    WORKERS
        .iter()
        .find(|entry| entry.asset == Some(asset))
        .expect("managed worker has a protocol role")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_worker_has_a_unique_public_id_and_asset() {
        let mut ids = std::collections::HashSet::new();
        let mut assets = std::collections::HashSet::new();
        for (entry, asset) in WORKERS.iter().zip(crate::model::PROTOCOLS) {
            assert_eq!(entry.asset, Some(asset));
            assert!(ids.insert(entry.id));
            assert!(assets.insert(entry.asset));
            assert_eq!(by_id(entry.id).unwrap().asset, Some(asset));
            assert_eq!(by_asset(asset).id, entry.id);
        }
        assert!(by_id("http").is_none());
        assert_eq!(by_id("bfd-peer").unwrap().role, Kind::Peer);
        assert_eq!(by_id("arp-client").unwrap().role, Kind::Client);
        assert_eq!(by_id("arp-client").unwrap().protocol, "arp");
    }
}
