# IGMP Member (`igmp_member`)

`igmp_member` holds real, persistent Linux IPv4 multicast memberships (`IP_ADD_MEMBERSHIP`).
The running Linux kernel emits genuine IGMP Reports; the worker never synthesizes raw IGMP Reports or ACKs.
A disposable same-image peer sends IGMPv2 Queries and correlates actual Reports captured on a separate interface against the source container's private read-only observer (`TCP 18088`).

## Configuration and link modes

All four top-level fields (`wire_profile`, `link`, `groups`, `query_profile`) are required. Unknown fields, unexpected `null` values, and wrong types are rejected.

```json
{
  "wire_profile": "linux-kernel-igmp-v2",
  "link": {"mode": "docker-bridge"},
  "groups": ["239.192.19.1"],
  "query_profile": {"version": 2, "max_response_code": 100}
}
```

- **`groups`**: 1 to 16 distinct canonical IPv4 addresses in `239/8`, order preserved (`GROUP_QUERY` verifies the first group).
- **`query_profile`**: fixed to IGMPv2 (`version: 2`, `max_response_code: 100`, i.e., 10 seconds).
- **`docker-bridge`** (default): creates a dedicated manager-owned internal Docker bridge (`plab-<dep>-<instance>-igmp-l2`) with `net.ipv4.conf.IFNAME.force_igmp_version=2` set on the source endpoint via Docker driver options. Source and verification peer use separate real veth interfaces and only `NET_RAW` after `CapDrop=ALL`. Explicit stop removes only an empty, ownership-verified network.
- **`host-interface`**: binds to an existing UP Ethernet interface with exactly one primary IPv4 address (`interface_ip`). Host interfaces, routes, and sysctls are never modified. A non-null `peer_interface` selects a different local Ethernet interface for built-in verification; `peer_interface: null` disables built-in verification and provides an explicit external-peer template.
- **`owned-vxlan`**: uses the typed local root helper (`protocols/igmp/igmp_member/worker/igmp_link.py`, also packaged at `/usr/share/doc/protocol-target-lab-igmp/tools/igmp_link.py`) to create and manage strictly project-owned kernel VXLAN interfaces with durable ownership receipts (`VNI 1..16777215`, `udp_port 1024..65535`, `mtu 576..9000 <= underlay MTU - 50`, inner `/16../30` distinct hosts and unicast MACs).

## CLI and API operations

```sh
plabctl describe igmp_member
printf '%s\n' '{"operation":"status","input":null}' | plabctl invoke igmp_member --input -
printf '%s\n' '{"operation":"runtime","input":null}' | plabctl invoke igmp_member --input -
printf '%s\n' '{"operation":"interfaces","input":null}' | plabctl invoke igmp_member --input -
printf '%s\n' '{"operation":"connection","input":null}' | plabctl invoke igmp_member --input -
printf '%s\n' '{"operation":"start","input":null}' | plabctl invoke igmp_member --input -
printf '%s\n' '{"operation":"verification.start","input":{"method":"ALL","path":"membership"}}' | plabctl invoke igmp_member --input -
printf '%s\n' '{"operation":"verification.status","input":null}' | plabctl invoke igmp_member --input -
printf '%s\n' '{"operation":"stop","input":null}' | plabctl invoke igmp_member --input -
```

## Runtime observation and verification

- Private observer port: `TCP 18088` (unpublished container address in `docker-bridge` mode; `127.0.0.1:18088` in `host-interface` / `owned-vxlan` modes).
- Every runtime snapshot independently cross-checks container ownership, `PLAB_RUNTIME_ID` 32-hex nonce, PID 1 `/proc/1/fd` socket inodes (AF_PACKET, UDP membership socket, TCP observer), `/proc/1/net/igmp` group reference counts, network namespace, and main-loop heartbeat age (`<= 2000 ms`).
- Verification cases: `GENERAL_QUERY` (2 rounds, all configured groups), `GROUP_QUERY` (2 rounds, first group), `ALL` (4 check groups, 4 actual Queries, `2N + 2` matched IGMPv2 Reports for `N` groups).
- Budgets: 90 s client budget (including conservative startup warmup upper bound and 12 s per round), 100 s manager execution deadline, and 5 s reserved cleanup timeout. Bounded real-time progress is streamed from the peer's stderr (`PLAB_IGMP_PROGRESS`).
- See [IGMP Acceptance Notes](igmp_acceptance.md) for offline build and verification boundaries.
