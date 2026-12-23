# DNS Server acceptance notes

`dns_server` migrates the legacy `dns-server` workspace (`dnsmasq 2.90` + DoT +
57 byte-exact laboratory fixtures) into the modular Protocol Target Lab
architecture.

## Verified behavior

- **Lifecycle and state separation**: saved and applied configurations remain
  separate across reloads; Web and `plabctl` share the same `dns_server` role
  module; unsaved Web drafts are preserved across role switches.
- **Standard resolution (`dnsmasq 2.90`)**: configured `A` / `AAAA` RRsets
  return exact transaction IDs, questions, addresses, and TTLs over enabled
  UDP, TCP, and DNS-over-TLS transports. Absent types at known names return
  `NODATA`; unknown names return `NXDOMAIN`.
- **Host-network isolation**: internal `dnsmasq` runs strictly on loopback
  (`127.0.0.1`), and only enabled public transports (`UDP`, `TCP`, `TLS`) are
  bound on `bind_ip`. Port preflight checks UDP/TCP/TLS conflicts against
  foreign listeners before stopping an existing worker.
- **DNS over TLS**: uses the cross-protocol laboratory certificate
  (`shared/tls/lab.crt`, `GET /api/tls/lab.crt`, CN `protocol-target-lab.test`).
  Trust anchor and hostname verification are enforced by the built-in client;
  plaintext connections and slow handshakes do not stall the accept loop.
- **Legacy fixtures**: all 57 public fixture IDs (`final`: 35 UDP + 20 stream,
  `short`: 1 UDP, `wrong-id`: 1 UDP) verify exact wire bytes, delays, close/hold
  behavior, and same-connection positive controls around silent fixtures.
- **Boundary and name-decoder safety**: 127-label 253-character compressed
  names, 16-address RRsets, TTL `0`/`86400`, and 32 maximum-length `AAAA` names
  across all three transports (390 checks) fit within the 768 KiB report budget;
  malformed compression cycles and excessive pointer chains fail closed.

## Delivery boundary

Built-in verification runs as a disposable container on the management host and
cannot establish reachability from another network node. Unmodified
`dnsmasq-2.90.tar.xz` source, GPLv2/GPLv3 license texts, and build recipes are
bundled inside the image under `/usr/share/doc/protocol-target-lab-dns/` and
exported with `make role-assets ROLE=dns_server`.
