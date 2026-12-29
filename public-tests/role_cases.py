"""Explicit test-only bindings. Never imported by the manager."""
import json
import sys
from pathlib import Path

__all__ = ["arp_client", "client", "modbus_tcp_client", "ntp_client", "sntp_client", "server", "MATRICES"]

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from protocols.arp.arp_client.tests import cases as arp_client
from protocols.bfd.bfd_peer.tests import cases as peer
from protocols.dhcp.dhcp_server.tests import cases as dhcp
from protocols.dicom.dicom_scp.tests import cases as dicom
from protocols.dlt645.dlt645_meter.tests import cases as dlt645
from protocols.dns.dns_server.tests import cases as dns
from protocols.ftp.ftp_server.tests import cases as ftp
from protocols.http.http_client.tests import cases as client
from protocols.http.http_server.tests import cases as server
from protocols.iec101.iec101_slave.tests import cases as iec101
from protocols.iec104.iec104_server.tests import cases as iec104
from protocols.igmp.igmp_member.tests import cases as igmp
from protocols.lldp.lldp_agent.tests import cases as lldp
from protocols.mail.imap_server.tests import cases as imap_server
from protocols.mail.pop_server.tests import cases as pop_server
from protocols.modbus.modbus_ascii_server.tests import cases as modbus_ascii
from protocols.modbus.modbus_rtu_over_tcp_server.tests import cases as modbus_rtu_over_tcp
from protocols.modbus.modbus_rtu_server.tests import cases as modbus_rtu
from protocols.modbus.modbus_tcp_client.tests import cases as modbus_tcp_client
from protocols.modbus.modbus_tcp_server.tests import cases as modbus_tcp
from protocols.mpls.mpls_icmp_echo_responder.tests import cases as mpls
from protocols.mqtt.mqtt_broker.tests import cases as mqtt
from protocols.mqtt_sn.mqtt_sn_gateway.tests import cases as mqtt_sn
from protocols.ntp.ntp_client.tests import cases as ntp_client
from protocols.ntp.ntp_server.tests import cases as ntp_server
from protocols.ntp.sntp_client.tests import cases as sntp_client
from protocols.ntp.sntp_server.tests import cases as sntp_server
from protocols.profinet.profinet_target.tests import cases as profinet
from protocols.rip.rip_v1_router.tests import cases as rip_v1
from protocols.rip.rip_v2_router.tests import cases as rip_v2
from protocols.rtcp.rtcp_receiver.tests import cases as rtcp
from protocols.rtp.rtp_receiver.tests import cases as rtp
from protocols.smtp.smtp_server.tests import cases as smtp
from protocols.soap.soap_server.tests import cases as soap
from protocols.telnet.telnet_server.tests import cases as telnet
from protocols.vxlan.vxlan_arp_responder.tests import cases as vxlan


ROOT = Path(__file__).resolve().parents[1]


def registered_matrices():
    modules = {
        Path(module.__file__).resolve(): module
        for module in (server, peer, dlt645, rtp, rtcp, telnet, mqtt_sn, dns, mqtt, iec104, iec101, vxlan, igmp, mpls, profinet, soap, smtp, ftp, dicom, modbus_tcp, modbus_rtu_over_tcp, modbus_rtu, modbus_ascii, ntp_server, sntp_server, lldp, dhcp, rip_v1, rip_v2, pop_server, imap_server)
    }
    result = {}
    for row in json.loads((ROOT / "product.json").read_text())["roles"]:
        role_id = row["role_id"]
        root = ROOT / "protocols" / row["protocol"] / role_id
        entry = json.loads((root / "manifest.json").read_text()).get("matrix")
        if entry:
            result[role_id] = modules.pop(root / entry)
    if modules:
        raise ValueError(f"Unlisted matrix modules: {list(modules)}")
    return result


MATRICES = registered_matrices()
