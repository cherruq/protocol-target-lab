# DHCP Server (`dhcp_server`)

## Overview

`dhcp_server` runs the upstream open-source daemon **`dnsmasq 2.90`** (`GPL-2.0-only OR GPL-3.0-only`), compiled offline with DHCPv4 enabled and DNS completely disabled at runtime (`port=0`), inside an isolated dual-bridge Linux Layer-2 container environment.

- **Protocol**: RFC 2131 / RFC 2132 DHCPv4 (UDP 67/68)
- **Role ID**: `dhcp_server` (`Kind::Service`)
- **Image**: `protocol-target-lab/dhcp:0.1.0` (`PLAB_DHCP_IMAGE`), built offline from `protocol-target-lab/dhcp-build:2.90`
- **Private Observer**: Read-only HTTP JSON listener on `<management_ipv4>:18091` (never published to host ports)

## Isolated Dual-Bridge Network (`owned-data-l2`)

To guarantee the lab DHCP server **never** serves leases onto the host's physical LAN while still supporting real Layer-2 Ethernet broadcast DORA exchanges between the server and attached test tools:

1. **`management` bridge**: Internal Docker bridge carrying only the server's read-only TCP `18091` observer and exact-owned disposable verification peers.
2. **`data` bridge**: Internal Docker bridge created with `--subnet <subnet_cidr> --gateway <first_host>` (preflight-checked against existing Docker networks and host routes to avoid IPAM overlap). The DHCP server attaches with static `--ip <server_ip>`.
3. **External-container-safe cleanup**: Stopping `dhcp_server` removes owned bridges only when empty. If external tool containers remain attached to `data`, the bridge is retained with a deferred-cleanup notice and external containers are never terminated.

## Configuration

All fields are required, strictly validated (`deny_unknown_fields`), and rendered directly into `/run/protocol-target-lab/dnsmasq.conf`:

| Field | Default | Constraints | Effect on `dnsmasq` |
| --- | --- | --- | --- |
| `subnet_cidr` | `"10.240.67.0/24"` | Canonical RFC 1918 `/24`..`/28` network | Creates `data` bridge `--subnet` (`.1` gateway) and DHCP Option 1 netmask |
| `server_ip` | `"10.240.67.2"` | Usable host in `subnet_cidr`, `!= gateway` | Assigned to `data` NIC (`--ip`) and advertised in Option 54 |
| `pool_start` | `"10.240.67.50"` | Usable host in `subnet_cidr` | Lower bound of `dhcp-range` |
| `pool_end` | `"10.240.67.150"` | `>= pool_start`, `<= 200` hosts, excludes `gateway` & `server_ip` | Upper bound of `dhcp-range` |
| `lease_seconds` | `300` | Integer `120..=86400` (`dnsmasq` min 120s) | `dhcp-range` lease duration (Option 51) |
| `router_ip` | `"10.240.67.1"` | `""` or canonical unicast IPv4 | `dhcp-option=option:router,<ip>` (or empty to suppress Option 3) |
| `dns_server_ip` | `"10.240.67.2"` | `""` or canonical unicast IPv4 | `dhcp-option=option:dns-server,<ip>` (or empty to suppress Option 6) |
| `domain_name` | `"dhcp.protocol-target-lab.test"` | `""` or 1..128 ASCII DNS domain | `dhcp-option=option:domain-name,<domain>` (omits Option 15 when empty) |
| `authoritative` | `true` | Boolean | Emits `dhcp-authoritative` (enables DHCPNAK on out-of-subnet requests) |
| `test_peer_mac` | `"02:42:ac:11:67:01"` | Canonical unicast non-zero MAC | Assigned to the disposable verification peer's `data` NIC |

## Built-in Verification (`client.py`)

Runs inside a disposable same-image peer container attached to `management` and `data` (`test_peer_mac`) using raw `AF_PACKET` sockets (without mutating container or host routes):

- `DORA_LEASE`: Executes `DHCPDISCOVER` -> `DHCPOFFER` -> `DHCPREQUEST` -> `DHCPACK`, verifies `yiaddr` in `[pool_start, pool_end]`, Option 54/1/51/3/6/15 exact matches (including omission when empty), verifies the active lease in the management observer's `dnsmasq.leases`, then sends `DHCPRELEASE` and verifies lease removal.
- `RENEW_NAK`: Sends an out-of-subnet INIT-REBOOT `DHCPREQUEST` for `192.0.2.99`; verifies `DHCPNAK` when `authoritative=true`, or silence + healthy follow-up `DHCPOFFER` when `authoritative=false`.
- `MALFORMED_RESILIENCE`: Sends a truncated/bad-magic-cookie UDP 67 datagram, verifies the passive observer records it, confirms `dnsmasq` keeps the same PID and remains healthy, and verifies a follow-up `DHCPDISCOVER` still yields `DHCPOFFER`.
- `ALL`: Executes all three checks sequentially, leaving zero lingering test leases.
