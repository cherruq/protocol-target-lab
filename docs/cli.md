# Agent CLI

The same package installs the management binary and its `plabctl` entry point.
The CLI uses the same management HTTP endpoint as the Web workbench. Set
`PLAB_URL` or pass `--url http://HOST:PORT`; the default is
`http://127.0.0.1:18000`. Use only on a controlled test network.

## Protocol role module calls

Use the exact `role_id` from the catalog. The release contains `http_server`,
`http_client`, `bfd_peer`, `dlt645_meter`, `rtp_receiver`, `rtcp_receiver`, `telnet_server`, `mqtt_sn_gateway`, `dns_server`, `mqtt_broker`, `iec104_server`, `iec101_slave`, `vxlan_arp_responder`, `arp_client`, `igmp_member`, `mpls_icmp_echo_responder`, `profinet_target`, `soap_server`, `smtp_server`, `ftp_server`, `dicom_scp`, `modbus_tcp_server`, `modbus_rtu_over_tcp_server`, `modbus_rtu_server`, `modbus_ascii_server`, `modbus_tcp_client`, `ntp_server`, `sntp_server`, `ntp_client`, `sntp_client`, `lldp_agent`, `dhcp_server`, `rip_v1_router`, `rip_v2_router`, `pop_server` and `imap_server`. For example, `plabctl describe http_client`
reads the same information as `GET /api/protocols/http_client/description`.
The role category `role`, protocol name `protocol` and instance `id` are
separate fields. Use `POST /api/roles/{role_id}/invoke` for direct JSON calls.

Use `plabctl protocols` to find published role IDs and `plabctl describe ROLE_ID`
to read the module's help. Invoke a module with
`plabctl invoke ROLE_ID --input request.json`. The file contains the same JSON
request as the Web workbench sends, for example:

```json
{"operation":"status","input":null}
```

The manager dispatches both callers to the same published module. `operation`
selects a module operation and `input` holds that operation's parameters; do
not add protocol-specific flags to `invoke`. Use the management endpoint only
on a controlled test network.

To add a role module, register its public ID, display metadata, Web page, help,
and handler in the static registry and bind its page in the frontend build.
Keep operation names and input validation in the module. Verify that the built
manager publishes the same role to Web and CLI and dispatches the same JSON
to the registered handler from either entry point.

Managed service roles support `logs` with `input: null` for a bounded snapshot.
Use `plabctl logs ROLE_ID --follow` for live log snapshots. Closing the live
view does not change the role's service or any running verification.

## Common commands

| Command | Result |
| --- | --- |
| `health` | Management process health and version |
| `protocols` | The published roles and their current state |
| `environment`, `assets list` | Docker conditions and runtime image availability |
| `describe ROLE_ID` | Module help and JSON request examples |
| `schema ROLE_ID` | Module input schema |
| `invoke ROLE_ID --input FILE\|-` | Submit a JSON operation from a file or stdin without protocol-specific flags |
| `logs ROLE_ID [--follow]` | Bounded or streaming log snapshots for roles that expose logs |

The CLI writes one JSON object on stdout for ordinary calls. An `accepted`
module reply is not the result of the task. Check the corresponding `status`
or `verification.status` operation explicitly. `--timeout` bounds ordinary
requests and log stream connection setup. If the CLI times out or loses
its connection, the invocation outcome is unconfirmed; it does not look up or
resubmit the request. Following logs is read-only and stays connected until
interrupted with Ctrl+C or closed by the server.

Local administration commands include `start`, `stop-all`, `status`,
`assets import DIRECTORY`, and `--version`. They run on the installed host.
See [HTTP Server](../protocols/http/http_server/docs/http.md),
[HTTP Client](../protocols/http/http_client/docs/http_client.md),
[BFD Peer](../protocols/bfd/bfd_peer/docs/bfd.md),
[DL/T645 Meter](../protocols/dlt645/dlt645_meter/docs/dlt645.md),
[RTP Receiver](../protocols/rtp/rtp_receiver/docs/rtp.md),
[RTCP Receiver](../protocols/rtcp/rtcp_receiver/docs/rtcp.md),
[Telnet Server](../protocols/telnet/telnet_server/docs/telnet.md),
[MQTT-SN Gateway](../protocols/mqtt_sn/mqtt_sn_gateway/docs/mqtt_sn.md),
[DNS Server](../protocols/dns/dns_server/docs/dns.md),
[MQTT Broker](../protocols/mqtt/mqtt_broker/docs/mqtt.md),
[IEC 104 Server](../protocols/iec104/iec104_server/docs/iec104.md),
[IEC 101 Slave](../protocols/iec101/iec101_slave/docs/iec101.md),
[VXLAN ARP Responder](../protocols/vxlan/vxlan_arp_responder/docs/vxlan.md),
[ARP Client](../protocols/arp/arp_client/docs/arp_client.md),
[IGMP Member](../protocols/igmp/igmp_member/docs/igmp.md),
[MPLS ICMP Echo Responder](../protocols/mpls/mpls_icmp_echo_responder/docs/mpls.md),
[PROFINET DCP/PTCP Target](../protocols/profinet/profinet_target/docs/profinet.md),
[SOAP Server](../protocols/soap/soap_server/docs/soap.md),
[SMTP Server](../protocols/smtp/smtp_server/docs/smtp.md),
[FTP Server](../protocols/ftp/ftp_server/docs/ftp.md),
[DICOM SCP](../protocols/dicom/dicom_scp/docs/dicom.md),
[Modbus TCP Server](../protocols/modbus/modbus_tcp_server/docs/modbus_tcp.md),
[Modbus RTU over TCP Server](../protocols/modbus/modbus_rtu_over_tcp_server/docs/modbus_rtu_over_tcp.md),
[Modbus RTU Server](../protocols/modbus/modbus_rtu_server/docs/modbus_rtu.md),
[Modbus ASCII Server](../protocols/modbus/modbus_ascii_server/docs/modbus_ascii.md),
[Modbus TCP Client](../protocols/modbus/modbus_tcp_client/docs/modbus_tcp_client.md),
[NTP Server](../protocols/ntp/ntp_server/docs/ntp_server.md),
[SNTP Server](../protocols/ntp/sntp_server/docs/sntp_server.md),
[NTP Client](../protocols/ntp/ntp_client/docs/ntp_client.md),
[SNTP Client](../protocols/ntp/sntp_client/docs/sntp_client.md),
[LLDP Agent](../protocols/lldp/lldp_agent/docs/lldp.md),
[DHCP Server](../protocols/dhcp/dhcp_server/docs/dhcp.md),
[RIPv1 Router](../protocols/rip/rip_v1_router/docs/rip_v1_router.md),
[RIPv2 Router](../protocols/rip/rip_v2_router/docs/rip_v2_router.md),
[POP3 Server](../protocols/mail/pop_server/docs/pop_server.md) and
[IMAP Server](../protocols/mail/imap_server/docs/imap_server.md) for examples.
