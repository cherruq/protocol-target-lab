pub mod arp;
pub mod bfd;
pub mod config;
#[cfg(feature = "test-role")]
pub mod counter;
pub mod dhcp;
pub mod dicom;
pub mod dlt645;
pub mod dns;
pub mod ftp;
pub mod http;
pub mod iec101;
pub mod iec104;
pub mod igmp;
pub mod lldp;
pub mod mail;
pub mod modbus;
pub mod mpls;
pub mod mqtt;
pub mod mqtt_sn;
pub mod ntp;
pub mod profinet;
pub mod rip;
pub mod rtcp;
pub mod rtp;
pub mod smtp;
pub mod soap;
pub mod telnet;
#[cfg(feature = "test-pair")]
pub mod test_pair;
pub mod verification;
pub mod vxlan;
pub use crate::framework::registry::{Entry, ProtocolRoleModule};

pub const MODULES: &[ProtocolRoleModule] = &[
    http::http_server::MODULE,
    bfd::bfd_peer::MODULE,
    http::http_client::MODULE,
    dlt645::dlt645_meter::MODULE,
    rtp::rtp_receiver::MODULE,
    rtcp::rtcp_receiver::MODULE,
    telnet::telnet_server::MODULE,
    mqtt_sn::mqtt_sn_gateway::MODULE,
    dns::dns_server::MODULE,
    mqtt::mqtt_broker::MODULE,
    iec104::iec104_server::MODULE,
    iec101::iec101_slave::MODULE,
    vxlan::vxlan_arp_responder::MODULE,
    arp::arp_client::MODULE,
    igmp::igmp_member::MODULE,
    mpls::mpls_icmp_echo_responder::MODULE,
    profinet::profinet_target::MODULE,
    soap::soap_server::MODULE,
    smtp::smtp_server::MODULE,
    ftp::ftp_server::MODULE,
    dicom::dicom_scp::MODULE,
    modbus::modbus_tcp_server::MODULE,
    modbus::modbus_rtu_over_tcp_server::MODULE,
    modbus::modbus_rtu_server::MODULE,
    modbus::modbus_ascii_server::MODULE,
    modbus::modbus_tcp_client::MODULE,
    ntp::ntp_server::MODULE,
    ntp::sntp_server::MODULE,
    ntp::ntp_client::MODULE,
    ntp::sntp_client::MODULE,
    lldp::lldp_agent::MODULE,
    dhcp::dhcp_server::MODULE,
    rip::rip_v1_router::MODULE,
    rip::rip_v2_router::MODULE,
    mail::pop_server::MODULE,
    mail::imap_server::MODULE,
    #[cfg(feature = "test-role")]
    counter::test_counter::MODULE,
    #[cfg(feature = "test-pair")]
    test_pair::test_pair_client::MODULE,
    #[cfg(feature = "test-pair")]
    test_pair::test_pair_server::MODULE,
];
pub use crate::framework::registry::runtime_images;
pub fn published_module(id: &str) -> Option<&'static ProtocolRoleModule> {
    MODULES.iter().find(|module| module.entry.role_id == id)
}

pub async fn stop_all(deployment: &str) -> anyhow::Result<()> {
    for module in MODULES {
        if let Some(stop) = module.stop_all {
            stop(deployment.to_owned()).await?;
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn published_modules_have_unique_ids_and_complete_bindings() {
        let product: serde_json::Value =
            serde_json::from_str(include_str!("../../../product.json")).unwrap();
        let expected = product["roles"]
            .as_array()
            .unwrap()
            .iter()
            .chain(
                product["test_roles"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|item| {
                        (cfg!(feature = "test-role") && item["protocol"] == "counter")
                            || (cfg!(feature = "test-pair") && item["protocol"] == "test_pair")
                    }),
            )
            .collect::<Vec<_>>();
        assert_eq!(MODULES.len(), expected.len());
        let public_ids: std::collections::HashSet<&str> = product["roles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["role_id"].as_str().unwrap())
            .collect();
        let mut names = std::collections::HashSet::new();
        let mut keys = std::collections::HashMap::new();
        for (module, id) in MODULES.iter().zip(expected) {
            assert_eq!(module.entry.protocol, id["protocol"]);
            let id = id["role_id"].as_str().unwrap();
            let manifest = module.manifest;
            assert!(manifest.state_files.values().all(|name| names.insert(name)));
            assert_eq!(module.entry.role_id, id);
            assert_eq!(manifest.role_id, id);
            assert_eq!(module.page, id);
            assert!(!module.entry.name.is_empty());
            assert!(!module.entry.protocol.is_empty());
            if public_ids.contains(id) {
                let implementation = manifest
                    .implementation
                    .as_deref()
                    .unwrap_or_else(|| panic!("missing implementation for {id}"));
                assert!(
                    !implementation.is_empty() && implementation == implementation.trim(),
                    "invalid implementation for {id}"
                );
            }
            if let Some((key, image)) = module.image() {
                if let Some(previous) = keys.insert(key, image) {
                    assert_eq!(previous, image);
                }
                assert!(!image.is_empty());
            }
        }
    }

    #[test]
    fn unpublished_role_ids_are_not_resolvable() {
        for id in [
            "http",
            "unknown_role",
            "legacy-role",
            "Bad_ID",
            "http__server",
        ] {
            assert!(published_module(id).is_none(), "{id}");
        }
    }
}
