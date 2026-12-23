# Telnet Server acceptance (`telnet_server`)

Role `telnet_server` provides Web/CLI configuration, lifecycle management,
bounded logs, live readiness probing, restart adoption, and same-image
disposable client verification for unmodified `telnetlib3 4.0.3` and
`wcwidth 0.6.0`. Its finite `ECHO`/`INFO`/`CLOSE` laboratory application
provides no system login, shell, command execution, authentication, or
encryption.

## Protocol and resource coverage

- An independent byte-oriented client verifies welcome/EOF close (`CONNECT`),
  binary `ECHO` with literal `0xFF`, `NUL`, `TAB`, `ESC` and fragmented writes,
  native `TTYPE`/`NAWS`/`TSPEED`/`XDISPLOC`/`NEW_ENVIRON` callbacks verified
  against live `INFO` metadata (`OPTIONS`), and native rejection (`DONT`/`WONT`)
  of unassigned options (`UNKNOWN_OPTION`). `AYT` is explicitly reported as
  unhandled.
- Fragmented commands, escaped `IAC IAC` bytes, dynamic window changes, and
  decoded line bounds (`64`–`65536` bytes excluding CRLF) are enforced.
- Empty, unfinished, and oversized subnegotiations (`> 65536` wire bytes) and
  excessive `NEW_ENVIRON` metadata (`> 16` names, `> 256` bytes per key/value,
  or `> 8192` total bytes) are isolated to the offending connection.
- A one-connection service (`max_connections = 1`) rejects excess concurrent
  connections and releases the slot promptly on close, allowing repeated `ALL`
  verification and manager readiness probes to succeed.

## Management and compatibility

- Full and partial configuration patches reject wrong types, unknown or null
  fields, empty patches, invalid IPv4 endpoints, ASCII control characters, and
  UTF-8 banners above 256 bytes.
- Saving configuration updates only the saved draft; running services continue
  serving the applied snapshot until an explicit restart.
- Host-network preflight checks validate bind IP availability and detect TCP
  listener conflicts before replacing a running container.
- Only `telnet_server` is published in the role catalog; legacy hyphenated IDs
  return `404` / `invalid_arguments`.

## Delivery boundary

- The runtime image `protocol-target-lab/telnet:0.1.0` builds offline with
  `make images ROLE=telnet_server` from the locked `python:3.12-slim-bookworm`
  digest and local hash-locked wheels under
  `protocols/telnet/telnet_server/image/third-party/`.
- Exported v3 role assets (`make role-assets ROLE=telnet_server`) include the
  image archive, worker sources, unit tests, acceptance cases, docs, build
  recipes, upstream wheels/sdists, and ISC/MIT/CPython license notices.
- The manager binary's Rust/Web license bundle (`THIRD_PARTY_LICENSES.txt` /
  `third-party/licenses.json`) describes its own closure separately from the
  Python worker image.
