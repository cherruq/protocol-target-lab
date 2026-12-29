# Protocol Target Lab

A local protocol workbench for **HTTP Server**, **HTTP Client**, **BFD Peer**, **DL/T645 Meter**, **RTP Receiver**, **RTCP Receiver**, **Telnet Server**, **MQTT-SN Gateway**, **DNS Server**, **MQTT Broker**, **IEC 104 Server**, **IEC 101 Slave**, **VXLAN ARP Responder**, **ARP Client**, **IGMP Member**, **MPLS ICMP Echo Responder**, **PROFINET DCP/PTCP Target**, **SOAP Server**, **SMTP Server**, **FTP Server**, **DICOM SCP**, **Modbus TCP Server**, **Modbus RTU over TCP Server**, **Modbus RTU Server**, **Modbus ASCII Server**, **Modbus TCP Client**, **NTP Server**, **SNTP Server**, **NTP Client**, **SNTP Client**, **LLDP Agent**, **DHCP Server**, **RIPv1 Router**, **RIPv2 Router**, **POP3 Server**, and **IMAP Server**.
The Rust manager serves a Web UI and the same JSON operations through `plabctl`.
Each published protocol role is compiled in; a deployment cannot load plugins.
Run the management endpoint on a controlled test network.

| Role | Use |
| --- | --- |
| [HTTP Server](protocols/http/http_server/docs/http.md) | Run an HTTP or HTTPS target, set responses, inspect logs, and run independent validation. |
| [HTTP Client](protocols/http/http_client/docs/http_client.md) | Send a single request or finite batch from a disposable execution container. |
| [BFD Peer](protocols/bfd/bfd_peer/docs/bfd.md) | Manage the A endpoint, inspect the B endpoint, and validate two sessions for the applied scenario. |
| [DL/T645 Meter](protocols/dlt645/dlt645_meter/docs/dlt645.md) | Run a finite DL/T645-2007 software meter over TCP, configure startup values/permissions, and run read-only or optional verification checks. |
| [RTP Receiver](protocols/rtp/rtp_receiver/docs/rtp.md) | Run an RFC3550 RTPv2 UDP structural receiver with opaque payloads and verify fresh received packets via a private loopback observer. |
| [RTCP Receiver](protocols/rtcp/rtcp_receiver/docs/rtcp.md) | Run an RFC3550 RTCPv2 SR+SDES compound UDP structural receiver and verify fresh received packets via a private loopback observer. |
| [Telnet Server](protocols/telnet/telnet_server/docs/telnet.md) | Run an unmodified `telnetlib3 4.0.3` Telnet target with finite `ECHO`/`INFO`/`CLOSE` lab commands and verify native IAC option negotiation. |
| [MQTT-SN Gateway](protocols/mqtt_sn/mqtt_sn_gateway/docs/mqtt_sn.md) | Run Eclipse Paho MQTT-SN UDP gateway 1.5.1 with a private loopback Mosquitto 2.0.18 broker and verify QoS 1 delivery and multicast `GWINFO` discovery. |
| [DNS Server](protocols/dns/dns_server/docs/dns.md) | Run unmodified `dnsmasq 2.90` over UDP/TCP/DoT or 57 byte-exact legacy DNS fixtures, inspect logs, and run independent validation. |
| [MQTT Broker](protocols/mqtt/mqtt_broker/docs/mqtt.md) | Run Eclipse Mosquitto 2.0.18 with full-packet-size backports over anonymous plain TCP (MQTT 3.1.1 / 5.0, QoS 0/1/2) and run independent publisher/subscriber validation. |
| [IEC 104 Server](protocols/iec104/iec104_server/docs/iec104.md) | Run `c104 2.2.1` (bundled `lib60870-C` with incremental TCP framing fix) over plain TCP with three finite point roles and independent APCI/ASDU validation. |
| [IEC 101 Slave](protocols/iec101/iec101_slave/docs/iec101.md) | Run unmodified `lib60870-C 2.4.1` dual-channel unbalanced slave (`1/1/1/1` & `2/2/2/3`) via software PTY/TCP with independent FT1.2 validation and an optional test-host PTY helper. |
| [VXLAN ARP Responder](protocols/vxlan/vxlan_arp_responder/docs/vxlan.md) | Run a finite IPv4 unicast VXLAN Ethernet/IPv4 ARP VTEP with 11 target-side modes, fixed peer return path, private loopback causal observer (`127.0.0.1:18085`), and independent validation. |
| [ARP Client](protocols/arp/arp_client/docs/arp_client.md) | Send single or finite batches of Ethernet/IPv4 ARP (WHOIS/response-fuzz), RARP, or InARP requests on an isolated Docker bridge or existing host Ethernet interface with optional inverse-responder validation. |
| [IGMP Member](protocols/igmp/igmp_member/docs/igmp.md) | Hold persistent native Linux kernel IPv4 multicast memberships (`239/8`) on an owned Docker bridge, existing host interface, or owned kernel VXLAN device with private TCP 18088 observation and IGMPv2 Query/Report validation. |
| [MPLS ICMP Echo Responder](protocols/mpls/mpls_icmp_echo_responder/docs/mpls.md) | Run a finite single-label MPLS (`0x8847`) to plain IPv4 (`0x0800`) ICMP Echo software target with 14 scenarios, private TCP 18089 observation, and layered L2/TX-boundary validation. |
| [PROFINET DCP/PTCP Target](protocols/profinet/profinet_target/docs/profinet.md) | Run three concurrent PROFINET L2 identities (native `p-net 0.2.0` DCP with persistent store + software PTCP-N/F nodes with 11 FollowUp scenarios) on private owned bridges with TCP 18087 observation and 24-check verification. |
| [SOAP Server](protocols/soap/soap_server/docs/soap.md) | Run a Python stdlib SOAP 1.1/1.2 + WSDL 1.1 target with deterministic `Ping`/`Echo`/`Add` operations, fault/error/malformed XML response modes, optional lab HTTPS, and independent validation. |
| [SMTP Server](protocols/smtp/smtp_server/docs/smtp.md) | Run unmodified `aiosmtpd 1.4.6` over TCP with optional lab `STARTTLS`, `AUTH PLAIN`/`LOGIN`, configurable response modes, bounded in-memory sink, and independent `smtplib` validation. |
| [FTP Server](protocols/ftp/ftp_server/docs/ftp.md) | Run unmodified `pyftpdlib 2.2.0` RFC 959 FTP target over TCP with bounded `PASV` port range, optional NAT `masquerade_address`, seeded isolated fixtures, optional quota-bounded writes, and independent `ftplib` validation. |
| [DICOM SCP](protocols/dicom/dicom_scp/docs/dicom.md) | Run unmodified `pynetdicom 3.0.4` + `pydicom 3.0.2` DICOM SCP supporting `C-ECHO`, bounded in-memory `C-STORE`, synthetic non-PHI `C-FIND`, optional lab TLS 1.2+, strict Called AE validation, and independent SCU verification. |
| [Modbus TCP Server](protocols/modbus/modbus_tcp_server/docs/modbus_tcp.md) | Run unmodified `pymodbus 3.17.0` Modbus TCP (MBAP) target on port 502 with seeded coils/registers, fault modes, optional writes, and independent verification. |
| [Modbus RTU over TCP Server](protocols/modbus/modbus_rtu_over_tcp_server/docs/modbus_rtu_over_tcp.md) | Run unmodified `pymodbus 3.17.0` Modbus RTU + CRC-16 over raw TCP target on port 502 with seeded coils/registers, fault modes, and independent verification. |
| [Modbus RTU Server](protocols/modbus/modbus_rtu_server/docs/modbus_rtu.md) | Run unmodified `pymodbus 3.17.0` Modbus RTU serial-over-TCP/PTY target (default port 5020) with host PTY bridge helper (`modbus_rtu_serial.py`) and independent verification. |
| [Modbus ASCII Server](protocols/modbus/modbus_ascii_server/docs/modbus_ascii.md) | Run unmodified `pymodbus 3.17.0` Modbus ASCII serial-over-TCP/PTY target (default port 5021) with host PTY bridge helper (`modbus_ascii_serial.py`) and independent verification. |
| [Modbus TCP Client](protocols/modbus/modbus_tcp_client/docs/modbus_tcp_client.md) | Send single or finite batches (1–100) of Modbus TCP FC01–FC06 requests from a disposable unprivileged `pymodbus 3.17.0` container. |
| [NTP Server](protocols/ntp/ntp_server/docs/ntp_server.md) | Run offline-compiled `chrony 4.9` (`chronyd -4 -d -x -U`) RFC 5905 NTPv4 UDP target on port 123 without modifying the host clock, with independent `ntplib 0.4.0` verification. |
| [SNTP Server](protocols/ntp/sntp_server/docs/sntp_server.md) | Run offline-compiled `chrony 4.9` (`chronyd -4 -d -x -U`, `cmdport 0`) stateless RFC 4330 SNTPv4 UDP target on port 123 with RFC 4330 verification checks. |
| [NTP Client](protocols/ntp/ntp_client/docs/ntp_client.md) | Send single or finite batches (1–100) of NTP v2/v3/v4 UDP queries from a disposable unprivileged `ntplib 0.4.0` container. |
| [SNTP Client](protocols/ntp/sntp_client/docs/sntp_client.md) | Send single or finite batches (1–100) of RFC 4330 SNTP v3/v4 unicast UDP queries from a disposable unprivileged `ntplib 0.4.0` container. |
| [LLDP Agent](protocols/lldp/lldp_agent/docs/lldp.md) | Run offline-compiled `lldpd 1.0.23` IEEE 802.1AB LLDP agent (`0x88CC` → `01:80:c2:00:00:0e`) on an isolated dual-bridge `owned-data-l2` network (`group_fwd_mask=0x4000`) with private TCP 18090 neighbor/counter observation and independent L2 verification. |
| [DHCP Server](protocols/dhcp/dhcp_server/docs/dhcp.md) | Run offline-compiled `dnsmasq 2.90` pure RFC 2131 / RFC 2132 DHCPv4 server (`port=0`, DNS disabled) on an isolated dual-bridge `owned-data-l2` subnet with private TCP 18091 lease/counter observation and independent DORA/NAK verification. |
| [RIPv1 Router](protocols/rip/rip_v1_router/docs/rip_v1_router.md) | Run offline-compiled `BIRD 2.20.1` RFC 1058 RIPv1 classful broadcast router (UDP 520, `version 1; version only on;`, no `protocol kernel`) on an isolated `owned-data-l2` dual-bridge network with private TCP 18092 live route-table/counter observation. |
| [RIPv2 Router](protocols/rip/rip_v2_router/docs/rip_v2_router.md) | Run offline-compiled `BIRD 2.20.1` RFC 2453 RIPv2 CIDR/VLSM multicast (`224.0.0.9`) router with optional plaintext authentication (UDP 520, `version 2; version only on;`, no `protocol kernel`) on an isolated `owned-data-l2` dual-bridge network with private TCP 18093 live route-table/counter observation. |
| [POP3 Server](protocols/mail/pop_server/docs/pop_server.md) | Run offline-compiled `Dovecot 2.3.21.1` RFC 1939 POP3 target (default port 110) with optional `STLS` + implicit `POP3S` (default 995), seeded ephemeral Maildir, read-only/writable mode, and independent `poplib` validation. |
| [IMAP Server](protocols/mail/imap_server/docs/imap_server.md) | Run offline-compiled `Dovecot 2.3.21.1` RFC 3501 IMAP4rev1 target (default port 143) with optional `STARTTLS` + implicit `IMAPS` (default 993), seeded ephemeral `INBOX`/`Archive` Maildir, read-only/writable mode, and independent `imaplib` validation. |

The published IDs are `http_server`, `http_client`, `bfd_peer`, `dlt645_meter`, `rtp_receiver`, `rtcp_receiver`, `telnet_server`, `mqtt_sn_gateway`, `dns_server`, `mqtt_broker`, `iec104_server`, `iec101_slave`, `vxlan_arp_responder`, `arp_client`, `igmp_member`, `mpls_icmp_echo_responder`, `profinet_target`, `soap_server`, `smtp_server`, `ftp_server`, `dicom_scp`, `modbus_tcp_server`, `modbus_rtu_over_tcp_server`, `modbus_rtu_server`, `modbus_ascii_server`, `modbus_tcp_client`, `ntp_server`, `sntp_server`, `ntp_client`, `sntp_client`, `lldp_agent`, `dhcp_server`, `rip_v1_router`, `rip_v2_router`, `pop_server` and `imap_server`.
The Web link `/?role_id=bfd_peer` selects the same role as
`plabctl describe bfd_peer`. See the [release inventory](product.json)
and [role development guide](docs/role-development.md). The three source
locations group full role IDs by protocol under `backend/src/protocols/`,
`frontend/src/protocols/` and `protocols/`. Within a protocol, keep shared code and delivery inputs in `common/` and each role in a directory named by its full ID.

## Build and check

Run `make fetch-deps` to prepare locked inputs, `make verify-deps` to check
local caches, and `make test` to run the project checks. `make build-ubuntu24`
builds the supported Linux amd64 distribution binary. Build the runtime
images with `make images` and make the Debian
package with `make deb PLAB_BINARY=.local/build/ubuntu24/target/release/protocol-target-lab`.

## Replace an installed release

`./scripts/deploy.sh --target USER@HOST` prepares the new package and runtime
images, then normally removes the old package and installs the new one. It
checks service state and installed package version before reporting success.
Keep the configuration and deployment marker together. A missing marker for
existing configuration leaves the manager read-only until ownership is restored.
This is a replacement, not an in-place upgrade or side-by-side installation.
It does not purge the old package data or import old state. Fresh configuration
and state live in `/etc/protocol-target-lab-roles` and
`/var/lib/protocol-target-lab-roles`. The version 5 document stores `role_id`. Leave previous
configuration and deployment markers in their original directories.
The old service is left running if
preparation fails; a failed switch is not reported as successful.

Open the management address (default port 18000) or run
`plabctl --url http://HOST:18000 protocols`. Read the
[CLI reference](docs/cli.md) or run `plabctl describe ROLE_ID` for request files.

Original code is MIT-licensed. See [third-party notices](THIRD_PARTY_NOTICES)
for the locked dependencies and runtime image components.

The Ubuntu build produces both the manager and `plab-http-client-worker`.
The HTTP Client image contains the standalone worker. Set
`PLAB_HTTP_CLIENT_WORKER` to override its build location. The worker is
delivered through the image, separately from the Debian package.

Deployment uses Python 3 on the initiating machine for the readiness check.
It verifies the transferred package digest, installed version, manager API,
Docker, image inventory and all published role states. With `--deb-only` the
target must already have the required images. Before removing the previous
package, the script checks image capabilities from
`protocols/<protocol>/<role_id>/manifest.json` and the owning protocol manifest. A failed switch requires operator
recovery. See [adding a compiled role](docs/role-development.md) for the
registration contract and cross-entry test.

## Offline runtime images

After building the runtime images, run `make role-assets` with Python 3.11+
to create `dist/role-assets`. Use `ASSET_DIR=path` for another new directory.
Transfer the whole directory together with the matching Debian package and
run `sudo plabctl assets import DIRECTORY` on the installed host. The importer
accepts only version 3 manifests and checks exact image-to-role bindings and every archive
digest before loading any image. Use a fresh export directory for each run. Pass
`ROLE=<role_id>` to `make images` or `make role-assets` to build or export a
single role image along with its source and build inputs.


Keep v2 exports with the previous manager. Build a fresh v3 export for this version.
The installed configuration remains at version 5. A shared runtime produces one
archive per logical image ID, including when selected through one of its roles.
The API still reports the Docker image ID for each role.
