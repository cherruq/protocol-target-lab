# VXLAN ARP Responder Acceptance Notes

## Scope and Boundaries

`vxlan_arp_responder` implements an autonomous finite IPv4 unicast VXLAN
Ethernet/IPv4 ARP VTEP with 11 target-side modes and a private read-only
loopback causal observer (`127.0.0.1:18085`).

- All 13 fields are validated strictly on save/patch; MAC addresses are
  normalized to lowercase and hashed canonically.
- Startup preflight checks local IPv4 address membership independently of
  `ip_nonlocal_bind`, verifies Docker port publications, inspects host
  `/proc/net/udp` (`07`/`01`) and `/proc/net/tcp` (`0A`) listeners, and probes
  exact target socket availability before replacing or starting the container.
- Adoption and readiness verify exact container ownership, `--network host`,
  `USER 0:0`, `Privileged == false`, private `IpcMode`/`PidMode`, minimal
  `NET_BIND_SERVICE` capability alone, all four `vxlan-*-schema=1` image labels,
  matching 32-hex `PLAB_RUNTIME_ID` label and environment variable, exact
  `/proc/1` socket inode ownership of all three endpoints (`udp` receive, `udp`
  source, `tcp` `127.0.0.1:18085`), and a fresh main-loop heartbeat (`<= 2000 ms`).

## Observation and Verification Evidence

- Every received datagram receives a monotonically increasing `request_id` and
  full raw SHA-256 linking `rx_accepted`/`rx_rejected` to `tx_actual` or
  `tx_suppressed`.
- `ALL` runs `ARP`, `RESERVED_BITS`, `REQUEST_THA`, and `INVALID_REQUEST` for
  two rounds each (8 checks) against the currently applied mode. Full 11-mode
  coverage requires 11 explicit configurations (`protocols/vxlan/vxlan_arp_responder/tests/cases.py`).
- Silent and rejected cases require both causal observer records and a 0.5 s
  quiet observation window with no unexpected wire Reply.
- Bounded budgets: 30 s client alarm, 3 s per-check deadline, 1 s observer
  request timeout, 8 pre-thread observer slots, 64 KiB observer response cap,
  256 cached events, 256 stdout log queue entries, and 128-byte payload previews.
- Local readiness does not prove remote reachability or a connected tunnel;
  same-host verification does not substitute for separate-node LAN testing.

## Independent Kernel Oracle & Provenance

- Original Linux kernel VXLAN/iproute2 tools may be used separately in a
  task-owned isolated L2 namespace to verify native ARP neighbor resolution
  against this VTEP. They are not bundled in the runtime image or required by
  the manager.
- The runtime image contains only original MIT-licensed Python standard-library
  code plus the digest-locked `python:3.12-slim-bookworm` base image (which
  retains its CPython and Debian notices).
