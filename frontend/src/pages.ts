import type { ComponentType } from "react";
import type { PageProps } from "./framework/page";
import Server from "./protocols/http/http_server/ServerPage";
import Client from "./protocols/http/http_client/ClientPage";
import Peer from "./protocols/bfd/bfd_peer/BfdPage";
import Dlt645Meter from "./protocols/dlt645/dlt645_meter/Dlt645Page";
import RtpReceiver from "./protocols/rtp/rtp_receiver/RtpPage";
import RtcpReceiver from "./protocols/rtcp/rtcp_receiver/RtcpPage";
import TelnetServer from "./protocols/telnet/telnet_server/TelnetPage";
import MqttSnGateway from "./protocols/mqtt_sn/mqtt_sn_gateway/MqttSnPage";
import DnsServer from "./protocols/dns/dns_server/DnsPage";
import MqttBroker from "./protocols/mqtt/mqtt_broker/MqttPage";
import Iec104Server from "./protocols/iec104/iec104_server/Iec104Page";
import Iec101Slave from "./protocols/iec101/iec101_slave/Iec101Page";
import VxlanArpResponder from "./protocols/vxlan/vxlan_arp_responder/VxlanPage";
import ArpClient from "./protocols/arp/arp_client/ArpPage";
import IgmpMember from "./protocols/igmp/igmp_member/IgmpPage";
import MplsIcmpEchoResponder from "./protocols/mpls/mpls_icmp_echo_responder/MplsPage";
import ProfinetTarget from "./protocols/profinet/profinet_target/ProfinetPage";
import SoapServer from "./protocols/soap/soap_server/SoapPage";
import SmtpServer from "./protocols/smtp/smtp_server/SmtpPage";
import FtpServer from "./protocols/ftp/ftp_server/FtpPage";
import DicomScp from "./protocols/dicom/dicom_scp/DicomPage";
import ModbusTcpServer from "./protocols/modbus/modbus_tcp_server/ModbusTcpPage";
import ModbusRtuOverTcpServer from "./protocols/modbus/modbus_rtu_over_tcp_server/ModbusRtuOverTcpPage";
import ModbusRtuServer from "./protocols/modbus/modbus_rtu_server/ModbusRtuPage";
import ModbusAsciiServer from "./protocols/modbus/modbus_ascii_server/ModbusAsciiPage";
import ModbusTcpClient from "./protocols/modbus/modbus_tcp_client/ModbusTcpClientPage";
import NtpServer from "./protocols/ntp/ntp_server/NtpServerPage";
import SntpServer from "./protocols/ntp/sntp_server/SntpServerPage";
import NtpClient from "./protocols/ntp/ntp_client/NtpClientPage";
import SntpClient from "./protocols/ntp/sntp_client/SntpClientPage";
import LldpAgent from "./protocols/lldp/lldp_agent/LldpPage";
import DhcpServer from "./protocols/dhcp/dhcp_server/DhcpPage";
import RipV1Router from "./protocols/rip/rip_v1_router/RipV1Page";
import RipV2Router from "./protocols/rip/rip_v2_router/RipV2Page";
import PopServer from "./protocols/mail/pop_server/PopPage";
import ImapServer from "./protocols/mail/imap_server/ImapPage";

export const pages: Record<string, ComponentType<PageProps>> = {
  "http_server": Server,
  "http_client": Client,
  "bfd_peer": Peer,
  "dlt645_meter": Dlt645Meter,
  "rtp_receiver": RtpReceiver,
  "rtcp_receiver": RtcpReceiver,
  "telnet_server": TelnetServer,
  "mqtt_sn_gateway": MqttSnGateway,
  "dns_server": DnsServer,
  "mqtt_broker": MqttBroker,
  "iec104_server": Iec104Server,
  "iec101_slave": Iec101Slave,
  "vxlan_arp_responder": VxlanArpResponder,
  "arp_client": ArpClient,
  "igmp_member": IgmpMember,
  "mpls_icmp_echo_responder": MplsIcmpEchoResponder,
  "profinet_target": ProfinetTarget,
  "soap_server": SoapServer,
  "smtp_server": SmtpServer,
  "ftp_server": FtpServer,
  "dicom_scp": DicomScp,
  "modbus_tcp_server": ModbusTcpServer,
  "modbus_rtu_over_tcp_server": ModbusRtuOverTcpServer,
  "modbus_rtu_server": ModbusRtuServer,
  "modbus_ascii_server": ModbusAsciiServer,
  "modbus_tcp_client": ModbusTcpClient,
  "ntp_server": NtpServer,
  "sntp_server": SntpServer,
  "ntp_client": NtpClient,
  "sntp_client": SntpClient,
  "lldp_agent": LldpAgent,
  "dhcp_server": DhcpServer,
  "rip_v1_router": RipV1Router,
  "rip_v2_router": RipV2Router,
  "pop_server": PopServer,
  "imap_server": ImapServer,
};
if (import.meta.env.MODE === "test-role") {
  const { default: Counter } = await import("./protocols/counter/test_counter/CounterPage");
  pages["test_counter"] = Counter;
}
if (import.meta.env.MODE === "test-pair") {
  const { default: PairClient } = await import("./protocols/test_pair/test_pair_client/Page");
  const { default: PairServer } = await import("./protocols/test_pair/test_pair_server/Page");
  pages["test_pair_client"] = PairClient;
  pages["test_pair_server"] = PairServer;
}
