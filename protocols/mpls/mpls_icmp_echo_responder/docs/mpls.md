# MPLS ICMP Echo Responder (`mpls_icmp_echo_responder`)

This role is a finite single-label MPLS/IPv4 ICMP Echo software target. It receives
an actual Ethernet unicast MPLS frame (EtherType `0x8847`), validates one ordinary
label (`S=1`) and an enclosed IPv4 ICMP Echo Request, and returns a plain unlabelled
IPv4 Echo Reply (EtherType `0x0800`) — or executes one of 13 configured target-side
fault/silent scenarios.

It is **not** a general MPLS LSR/LER, label-switching router, LDP/RSVP implementation,
or RFC 4379 MPLS OAM Echo service. Starting it changes no host MPLS routes, labels,
kernel modules, or sysctls.

## Configuration

All nine top-level fields are required. Unknown fields, `null` values, wrong types,
and boolean integers are rejected. `link` and `scenario` tagged objects are replaced
atomically when patched; saving configuration does not restart a running target.

```json
{
  "wire_profile": "mpls-single-label-ipv4-icmp-echo",
  "link": { "mode": "docker-bridge" },
  "source_mac": "02:00:00:00:58:20",
  "source_ip": "198.18.58.20",
  "client_mac": "02:00:00:00:58:10",
  "client_ip": "198.18.58.10",
  "label": 58,
  "reply_ttl": 64,
  "scenario": { "mode": "normal" }
}
```

- `label`: integer `16..1048575` (20-bit single ordinary MPLS label).
- `reply_ttl`: integer `1..255`.
- `source_mac` / `client_mac`: distinct nonzero unicast 6-octet MAC addresses (stored lowercase).
- `source_ip` / `client_ip`: distinct canonical nonzero unicast IPv4 addresses (excluding `0/8`, multicast, and `255.255.255.255`). They are simulated protocol roles, not OS addresses assigned by the worker. Preflight rejects collisions with real OS/bridge/gateway addresses (including mutated `wrong-ip-src` / `wrong-ip-dst` addresses).
- `link`:
  - `{"mode": "docker-bridge"}` (default): creates a manager-owned internal Docker bridge (`plab-<dep8>-<instance>-mpls-l2`, bridge device `plmpp<hash10>`) with distinct real veth endpoints and configured MACs for source and disposable verification peer.
  - `{"mode": "host-interface", "interface": "eth0"}`: read-only check of an existing `UP` Ethernet interface whose actual MAC equals `source_mac`. Changes no interface, address, MAC, route, neighbor, module, or sysctl. Preflight rejects conflicting native MPLS routes (when `/proc/sys/net/mpls/platform_labels` exists) and conflicting OS IPv4 addresses. Builtin verification requires exactly one different existing `UP` Ethernet interface matching `client_mac`; otherwise use the manual external same-image peer command.

## Wire Behavior and Scenarios

The source binds a single `AF_PACKET` `SOCK_RAW`/`ETH_P_ALL` socket with a fixed
4-instruction cBPF filter admitting EtherType `0x8847` only (`PACKET_AUXDATA` enabled).
`PACKET_OUTGOING`, truncated captures, and VLAN-tagged frames are rejected.

Only one shim with `S=1`, exact configured `label`, and `MPLS TTL >= 2` is accepted.
Inner IPv4 must have `IHL=5`, complete `TotalLength >= 28`, valid IP and ICMP checksums,
nonzero IP TTL, protocol `1`, and ICMP `Type=8, Code=0` (no IP options, MF, or nonzero
fragment offset; DF allowed). Ethernet tail padding is excluded from echoed ICMP data.

| Applied scenario | Output behavior |
| --- | --- |
| `normal` | Plain IPv4 (`0x0800`) ICMP Echo Reply (swapped MAC/IP, Type 0/Code 0, exact ID/Seq/payload, configured `reply_ttl`, incrementing IPv4 ID, padded to >= 60 bytes outside IP TotalLength) |
| `silent` | Accept valid request, suppress reply |
| `wrong-eth-src` / `wrong-eth-dst` | XOR last byte of corresponding MAC with `1` |
| `wrong-ip-src` / `wrong-ip-dst` | XOR last IPv4 byte with `1` and recompute checksums |
| `wrong-id` / `wrong-seq` | Add `1` modulo `65536` and recompute ICMP checksum |
| `wrong-payload` | XOR first payload byte with `1` (empty payload becomes `0x01`), recompute IP/ICMP lengths and checksums |
| `bad-ip-checksum` / `bad-icmp-checksum` | Flip low bit of corresponding checksum |
| `short-ethernet` | Truncate reply to 13 bytes (`dst6 + src6 + 0x08`); Linux kernel may reject TX with `EINVAL` (22) without killing the target |
| `short-ipv4` | Truncate reply to 33 bytes (incomplete IPv4 header) |
| `short-icmp` | Truncate reply to 41 bytes (incomplete ICMP header) |

## CLI and Layered Verification

```sh
plabctl describe mpls_icmp_echo_responder
printf '%s\n' '{"operation":"interfaces","input":null}' | plabctl invoke mpls_icmp_echo_responder --input -
printf '%s\n' '{"operation":"start","input":null}' | plabctl invoke mpls_icmp_echo_responder --input -
printf '%s\n' '{"operation":"runtime","input":null}' | plabctl invoke mpls_icmp_echo_responder --input -
printf '%s\n' '{"operation":"verification.start","input":{"method":"ALL","path":"echo"}}' | plabctl invoke mpls_icmp_echo_responder --input -
```

The private read-only observer listens on TCP `18089` (internal bridge address in
`docker-bridge` mode, `127.0.0.1:18089` in `host-interface` mode). It is never an MPLS
business port or protocol ACK.

- Standard cases (`ECHO`, `TC_TTL`, `PADDING`, `INVALID_REQUEST` — 2 checks each; `ALL` — 8 checks) verify the **current applied scenario** on the `ethernet_receive` layer (30 s client budget, 3 s per check, 40 s manager execution limit + 5 s cleanup reserve).
- Under `short-ethernet`, kernel `EINVAL` (22) rejection of 13-byte frames produces `outcome: "environment_limited"` (`passed: false`) on receive-layer cases rather than a false pass.
- Opt-in `TX_BOUNDARY` (only available when `scenario.mode == "short-ethernet"` and source image carries `io.protocol-target-lab.mpls-tx-boundary-schema=1`, never included in `ALL`) runs 6 checks (`ECHO`, `TC_TTL`, `PADDING` × 2) with pre- and post-invalid-request controls (18 actual requests, 0 peer replies) on `verification_layer: "tx_boundary"` to verify exact 13-byte `EINVAL` rejection and continued target health without claiming 13-byte wire reception.

## Building Offline Images

```sh
make images ROLE=mpls_icmp_echo_responder
make role-assets ROLE=mpls_icmp_echo_responder
```
