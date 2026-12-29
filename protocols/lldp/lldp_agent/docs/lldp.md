# LLDP Agent (`lldp_agent`)

## Overview

`lldp_agent` runs the upstream open-source IEEE 802.1AB Link Layer Discovery Protocol daemon **`lldpd 1.0.23`** (compiled offline with embedded `libevent`, `--disable-privsep`, and LLDP-only protocol support) inside an isolated dual-bridge Linux Layer-2 container environment.

- **Protocol**: IEEE 802.1AB LLDP (`EtherType 0x88CC`, Nearest Bridge multicast destination `01:80:c2:00:00:0e`)
- **Role ID**: `lldp_agent` (`Kind::Peer`)
- **Image**: `protocol-target-lab/lldp:0.1.0` (`PLAB_LLDP_IMAGE`), built offline from `protocol-target-lab/lldp-build:1.0.23`
- **Private Observer**: Read-only HTTP JSON listener on `<management_ipv4>:18090` (never published to host ports)

## Isolated Dual-Bridge Network (`owned-data-l2`)

To prevent LLDP multicast traffic from leaking onto physical host networks while still allowing real Ethernet `01:80:c2:00:00:0e` forwarding between the agent and peer/tool containers:

1. **`management` bridge**: Internal Docker bridge carrying only the agent's read-only TCP `18090` observer and exact-owned built-in verification peers.
2. **`data` bridge**: Internal Docker bridge with Linux sysfs `group_fwd_mask=0x4000` (`16384`) enabled on the owned host bridge so `01:80:c2:00:00:0e` Nearest Bridge frames forward between attached containers.
3. **External-container-safe cleanup**: Stopping `lldp_agent` removes owned bridges only when empty. If external tool containers remain attached to `data`, the bridge is retained with a deferred-cleanup notice and external containers are never terminated.

## Configuration

All fields are required, validated strictly (`deny_unknown_fields`), and applied directly to `lldpd` via argv lists (zero shell execution):

| Field | Default | Constraints | Effect on `lldpd` |
| --- | --- | --- | --- |
| `system_name` | `"plab-lldp-agent"` | `^[A-Za-z0-9._-]{1,64}$` | `lldpcli configure system hostname` (TLV=5) |
| `system_description` | `"Protocol Target Lab LLDP Agent"` | 1..128 safe printable ASCII | `lldpd -k -S` & `lldpcli configure system description` (TLV=6) |
| `port_description` | `"lab-data-0"` | 1..64 safe printable ASCII | `lldpcli configure ports <data> lldp portdescription` (TLV=4) |
| `tx_interval` | `5` | integer `1..=300` seconds | `lldpcli configure lldp tx-interval` |
| `tx_hold` | `4` | integer `2..=10` | `lldpcli configure lldp tx-hold` (TTL = `tx_interval * tx_hold`, TLV=3) |
| `receive_only` | `false` | boolean | `lldpd -r` + `lldpcli configure lldp status rx-only` |
| `agent_mac` | `"02:42:ac:11:88:cc"` | canonical unicast MAC, != `test_peer_mac` | Assigned to the agent's `data` bridge NIC |
| `test_peer_mac` | `"02:42:ac:11:88:cd"` | canonical unicast MAC, != `agent_mac` | Assigned to the disposable verification peer's `data` bridge NIC |

## Built-in Verification (`client.py`)

Runs inside a disposable same-image peer container attached to `management` and `data` (`test_peer_mac`):

- `RX_ADVERTISEMENT`: Sniffs real `0x88CC` frames from `agent_mac` to `01:80:c2:00:00:0e` and verifies Chassis ID, Port ID, TTL (`tx_interval * tx_hold`), System Name, System Description, and Port Description (for `tx_interval > 10s`, sends a short-lived IEEE 802.1AB fast-TX neighbor trigger and cleans it up with `TTL=0` in `finally` so long intervals up to `300s` verify promptly); when `receive_only=true`, verifies zero transmitted frames during a bounded quiet window.
- `TX_NEIGHBOR_DISCOVERY`: Transmits a synthetic IEEE 802.1AB LLDPDU from `test_peer_mac`, verifies `lldpd` learns the neighbor via the management observer, and sends a `TTL=0` shutdown LLDPDU to flush the temporary neighbor cleanly.
- `MALFORMED_RESILIENCE`: Sends a truncated/invalid `0x88CC` frame, verifies `lldpd` remains alive with the same PID and continues parsing subsequent valid LLDPDUs.
- `ALL`: Runs all three checks sequentially.
