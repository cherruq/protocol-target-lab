# DNS Server (`dns_server`)

DNS Server runs unmodified `dnsmasq 2.90` behind a Python supervisor and
independent standard-library verification client, or serves explicit byte-exact
legacy DNS laboratory fixtures.

- **Standard profile (`standard`)**: serves configured `A` / `AAAA` static
  records, `NODATA` for absent record types at known names, and `NXDOMAIN` for
  unknown names. It never forwards queries to upstream public resolvers, excludes
  system hosts and default `dnsmasq` configuration, and compiles out DHCP, TFTP,
  authoritative zones, and script hooks.
- **DNS over TLS (`tls_enabled`)**: serves DoT on a separate TCP port (default
  `1853`) using the shared public laboratory certificate (`GET /api/tls/lab.crt`,
  CN `protocol-target-lab.test`), proxying framed DNS queries to the same
  `dnsmasq` instance (or matching stream fixtures in `legacy-fixtures` mode).
- **Legacy fixtures profile (`legacy-fixtures`)**: serves 57 finite, byte-exact
  laboratory request/response scenarios across `final` (35 UDP + 20 TCP/TLS
  stream), `short` (1 UDP), and `wrong-id` (1 UDP), including malformed packets,
  delayed frames, truncation, held-open silence, and controlled NOTIFY / UPDATE
  / DSO fixtures. It does not perform real zone updates or DSO subscriptions.

## Default configuration

```json
{
  "bind_ip": "0.0.0.0",
  "port": 15353,
  "udp_enabled": true,
  "tcp_enabled": true,
  "records": [
    {
      "name": "device.test",
      "record_type": "A",
      "value": "192.0.2.28",
      "ttl": 60
    }
  ]
}
```

Optional extension fields (omitted when set to defaults):

- `tls_enabled`: `false` (boolean)
- `tls_port`: `1853` (`1..65535`; must differ from `port` when both TCP and TLS are enabled)
- `response_profile`: `"standard"` or `"legacy-fixtures"`
- `fixture_set`: `"final"`, `"short"`, or `"wrong-id"` (`short` and `wrong-id` require UDP only when `response_profile` is `"legacy-fixtures"`)

Constraints:

- `bind_ip` accepts unicast IPv4 or `0.0.0.0`; `port` and `tls_port` are `1..65535`.
- At least one of `udp_enabled`, `tcp_enabled`, or `tls_enabled` must be enabled.
- `records` holds 1–32 `A` / `AAAA` entries. Names use ASCII labels (`1..63` chars,
  alphanumeric and interior hyphens, total `<=253`, trailing dot stripped,
  case-insensitive). Each `(name, record_type)` RRset allows up to 16 unique
  addresses with a consistent TTL (`0..86400`).

## Host-network port isolation

Under host networking (`--network host`), the supervisor runs `dnsmasq 2.90`
exclusively on `127.0.0.1` (auto-selected from private loopback ports starting
at `28353`, isolated from `18081` RTP, `18082` RTCP, and `28897` MQTT-SN) and
binds public listeners **only** for the transports enabled in configuration.
Disabled transports are never opened on the host. The container runs as
non-root `65532:65532` and does not alter host resolver settings.

## Build and offline assets

```sh
# Online preparation: locked Python base plus compiler build image
make fetch-deps
# Offline runtime image build (no network during docker build)
make images ROLE=dns_server
# Export v3 offline asset bundle with corresponding source and licenses
make role-assets ROLE=dns_server
```

The runtime image is `protocol-target-lab/dns:0.2.2` built via
`protocol-target-lab/dns-build:2.90`. Unmodified `dnsmasq-2.90.tar.xz`, both
GPL license texts (`COPYING`, `COPYING-v3`), build recipes, and
`dependencies.lock.json` are included under `protocols/dns/dns_server/image/`
and inside the image at `/usr/share/doc/protocol-target-lab-dns/`.

## CLI and verification

```sh
plabctl describe dns_server
plabctl invoke dns_server --input request.json
```

Example verification request (`request.json`):

```json
{
  "operation": "verification.start",
  "input": {
    "method": "ALL",
    "path": "ALL"
  }
}
```

`method` accepts an enabled transport (`UDP`, `TCP`, `TLS`) or `ALL`. `path`
accepts `ALL`, a configured record name (in `standard` mode), or an active
fixture ID (in `legacy-fixtures` mode). Built-in verification runs on the
management host against the currently applied container with a 30-second client
deadline and a 768 KiB report cap; it does not replace cross-node testing.
See [DNS acceptance notes](dns_acceptance.md).
