# Shared protocol guidance

Use `plabctl protocols` to list public role IDs. The production catalog contains
`http_server`, `http_client`, `bfd_peer`, `dlt645_meter`, `rtp_receiver`, `rtcp_receiver`, `telnet_server`, `mqtt_sn_gateway`, `dns_server`, `mqtt_broker`, `iec104_server`, `iec101_slave`, `vxlan_arp_responder`, `arp_client`, `igmp_member`, `mpls_icmp_echo_responder`, `profinet_target`, `soap_server`, `smtp_server`, `ftp_server`, `dicom_scp`, `modbus_tcp_server`, `modbus_rtu_over_tcp_server`, `modbus_rtu_server`, `modbus_ascii_server`, `modbus_tcp_client`, `ntp_server`, `sntp_server`, `ntp_client`, `sntp_client`, `lldp_agent`, `dhcp_server`, `rip_v1_router`, `rip_v2_router`, `pop_server` and `imap_server`. Read any role with
`plabctl describe ROLE_ID`. The CLI and browser use the manager's
`/api/protocols/{role_id}/description` and `/api/descriptions` resources.

The CLI JSON envelope contains `ok`, `command` and `data`. The description
includes identity, sections, notes and example requests. Save a value from
`data.requests` as a JSON file and invoke it with
`plabctl invoke ROLE_ID --input request.json`. Read the example first.
An example can change the saved settings, start a service or send traffic.

For the shipped roles, `configuration.schema` equals the result of
`plabctl schema ROLE_ID`. Services distinguish saved settings from applied
settings and include connection and verification details. See [HTTP Client](../protocols/http/http_client/docs/http_client.md) for the request model.

Store role-specific entries in `protocols/<protocol>/<role_id>/descriptions/zh-CN.json`.
The manager adds the role scope from its static registration. Keep entries shared within one protocol in its `common/descriptions/zh-CN.json`. Declare the file as `guidance` in its protocol manifest. Keep cross-protocol entries in `backend/descriptions/zh-CN.json` with explicit `role_ids`.
The manager publishes one catalog with the version and unique entry keys. The browser fetches
matching text when the version changes and keeps local edits. A description
read never starts a service, sends a target request or launches verification.
