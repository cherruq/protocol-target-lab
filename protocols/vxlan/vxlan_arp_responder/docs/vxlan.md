# VXLAN ARP Responder (`vxlan_arp_responder`)

`vxlan_arp_responder` is a finite IPv4 unicast VTEP for Ethernet/IPv4 ARP.
It validates a current VXLAN/Ethernet/ARP Request and returns a newly constructed
ARP Reply, or the configured target-side fault. It is not a UDP echo, a general
learning bridge, or an arbitrary inner-Ethernet carrier. VLAN/QinQ, multicast
VXLAN, GBP/GPE, EVPN, IPv4/ICMP replies, and physical network performance are
outside this profile.

## Configuration

All 13 configuration fields are required:

```json
{
  "wire_profile": "vxlan-ipv4-arp",
  "bind_ip": "127.0.0.1",
  "port": 4789,
  "peer_ip": "127.0.0.2",
  "peer_port": 4789,
  "source_port": 55029,
  "vni": 1000,
  "inner_ip": "198.18.0.20",
  "inner_mac": "02:00:00:00:00:20",
  "requester_ip": "198.18.0.10",
  "requester_mac": "02:00:00:00:00:10",
  "reply_padding": 0,
  "scenario": { "mode": "normal" }
}
```

- `wire_profile` must be the exact literal `"vxlan-ipv4-arp"`.
- `bind_ip`, `peer_ip`, `inner_ip`, and `requester_ip` are explicit unicast IPv4
  addresses; the `0.0.0.0/8` range is rejected except exact `requester_ip = "0.0.0.0"`
  for ARP probes.
- `inner_ip != requester_ip`, and `inner_mac != requester_mac` (both must be
  nonzero unicast six-octet colon-separated hex MAC addresses; mixed case is
  accepted and canonically saved/hashed in lowercase).
- `port` and `peer_port` are `1..65535`; `source_port` is `49152..65535`;
  `vni` is `0..16777215` (VNI 0 is supported).
- `reply_padding` is strictly `0` or `18`, producing inner 42 or 60 bytes
  (excluding FCS) and VXLAN UDP bodies of 50 or 68 bytes.
- Saving validates syntax and cross-field constraints; starting verifies actual
  local interface address membership (independent of `ip_nonlocal_bind`) and
  endpoint availability.

## Runtime & Transport

The service container runs with `--network host`, `USER 0:0`, `--ipc private`,
`--cap-drop ALL`, and `--cap-add NET_BIND_SERVICE` only. There is no `NET_RAW`,
`NET_ADMIN`, kernel device access, Docker-socket mount, or host network
mutation.

It owns two exclusive UDP sockets: `bind_ip:port` receives incoming VXLAN ARP
Requests, and `bind_ip:source_port` sends Replies to the fixed `peer_ip:peer_port`
endpoint. It never reflects replies back to the Request's source port. Same
outer IP is permitted only when `port`, `source_port`, and `peer_port` are all
distinct.

## Request Gate and 11 Target Modes

A valid Request requires a complete 8-byte VXLAN header with `I=1` and matching
`vni`, Ethernet EtherType `0x0806`, broadcast or `inner_mac` destination,
`requester_mac` source, ARP `htype=1`, `ptype=0x0800`, `hlen=6`, `plen=4`,
`opcode=1`, matching `requester_mac`/`requester_ip`, and target IP `inner_ip`,
sent from outer source `peer_ip`. Request THA and other base VXLAN flag/reserved
bits are ignored and recorded. Invalid Requests are rejected (`rx_rejected`) and
never produce a Reply or suppression business event.

| Mode | Target output |
| --- | --- |
| `normal` | Complete normal ARP Reply |
| `silent` | Causal suppression (`tx_suppressed`), no wire datagram |
| `wrong-vni` | `vni + 1` with 24-bit wrap |
| `clear-i` | VXLAN `I` bit cleared |
| `wrong-eth-dst` | Inner destination MAC last octet XOR 1 |
| `wrong-sha` | ARP SHA last octet XOR 1 |
| `wrong-spa` | ARP SPA last octet XOR 1 |
| `wrong-tha` | ARP THA last octet XOR 1 |
| `wrong-tpa` | ARP TPA last octet XOR 1 |
| `short-header` | Exactly the first 7 bytes |
| `short-arp` | Exactly the first 49 bytes (regardless of `reply_padding`) |

## Private Loopback Observer & CLI Calls

A private read-only observer binds strictly to `127.0.0.1:18085` (isolated from
other roles' loopback ports). The manager correlates the owned container's PID,
`StartedAt`, all three socket inodes (`/proc/1/fd` + `/proc/1/net/{tcp,udp}`),
per-container 32-hex `PLAB_RUNTIME_ID` nonce, `boot_id`, and canonical
normalized configuration hash.

Invoke the role through the uniform `plabctl` CLI:

```bash
# Inspect module description and example requests
plabctl describe vxlan_arp_responder

# Query read-only runtime status snapshot
printf '%s\n' '{"operation":"runtime","input":null}' | plabctl invoke vxlan_arp_responder --input -

# Run current-mode verification (ALL = 4 cases x 2 rounds = 8 checks)
printf '%s\n' '{"operation":"verification.start","input":{"method":"ALL","path":"arp"}}' | plabctl invoke vxlan_arp_responder --input -
```

## Verification Scope

Built-in verification runs a same-image disposable client container on the
manager host (`ARP`, `RESERVED_BITS`, `REQUEST_THA`, `INVALID_REQUEST`, or
`ALL`). Each check sends a fresh 16-byte nonce in legal trailing padding,
correlates the exact raw Request SHA-256 with the observer's causal events,
verifies exact wire bytes or 0.5 s quiet observation, and confirms target
identity did not change during the run.

`ALL` verifies the currently applied mode only (8 checks); covering all 11
modes requires configuring and applying each mode explicitly. Same-host built-in
verification requires `peer_ip` to be locally assigned and `peer_port` free,
and does not substitute for cross-node or kernel VXLAN interoperability testing.
