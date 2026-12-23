# Telnet Server (`telnet_server`)

This role runs the real, unmodified `telnetlib3 4.0.3` asyncio protocol stack
with `wcwidth 0.6.0` and a finite original laboratory application. It provides
no operating-system login, shell execution, filesystem command, or credentials.

```json
{"bind_ip":"0.0.0.0","port":2323,"banner":"Protocol Target Lab Telnet","max_connections":16,"max_line_bytes":4096}
```

The container runs with `--network host` and listens directly on the configured
IPv4 `bind_ip` (unicast or `0.0.0.0`) and TCP `port` (`1`–`65535`).
`max_connections` is an integer `1`–`128`, counting concurrent accepted
connections rather than cumulative historical connections. `max_line_bytes` is
an integer `64`–`65536` and counts the decoded application line including its
command but excluding one final CRLF; an escaped `IAC IAC` counts as one
application byte. `banner` is nonempty UTF-8, at most 256 encoded bytes, and
contains no ASCII control character (`0`–`31` or `127`). Unknown/null fields
and incorrect types are rejected.

The non-root server (`65532:65532`) stays in the foreground, logs bounded JSON
event summaries to stdout, and has no global duration, request count, or
session idle expiry. `SIGTERM` closes the listener and active connections.
Exceeding `max_connections` rejects only the excess connection; an overlong
decoded line receives `ERROR line too long` and closes that connection.

## Native negotiation and the experiment application

Incoming bytes pass through the native incremental IAC parser. The wrapper
retains native `super()` behavior for `TTYPE`, `NAWS`, `TSPEED`, `XDISPLOC`,
and `NEW_ENVIRON` callbacks; it observes actual values and exposes native
session metadata through `INFO`. It does not manufacture protocol
acknowledgements for options whose RFCs have none. Native terminal-type loop
termination is preserved. Unsupported option requests receive native
`DONT`/`WONT`. `AYT` is unhandled by `telnetlib3 4.0.3` and is explicitly
reported as `"ayt": "unhandled"`. Compression is disabled.

After negotiation, the server sends:

```text
PLAB TELNET {configured banner}\r\n
```

Commands are byte-oriented and terminated by CRLF:

- `ECHO <data>` returns the original data followed by CRLF with native writer
  IAC escaping active.
- `INFO` returns one JSON line with native terminal type, rows/columns, speed,
  display location, received environment values, observed callback names, and
  `ayt: "unhandled"`. Display strings are bounded to 256 UTF-8 bytes.
- `CLOSE` closes the connection normally. Unknown input returns
  `ERROR unknown command`; it is never executed.

Resource guards apply per connection:

- An incremental per-frame subnegotiation (`SB`) budget of 65536 wire bytes
  bounds unfinished subnegotiation before native parsing and resets after `SE`.
- Empty or malformed native negotiation exceptions are isolated to that
  connection with a bounded log event.
- `NEW_ENVIRON` permits at most 16 distinct environment names per connection,
  8192 total UTF-8 bytes across the merged current mapping, and at most 256
  bytes per name/value, checked before updating native metadata.
- Native transport write buffers exceeding 65536 bytes abort that connection
  locally.

## Role operations and CLI calls

Use `plabctl describe telnet_server` and `plabctl schema telnet_server` to
inspect the role contract, or invoke operations with
`plabctl invoke telnet_server --input request.json`:

```json
{"operation":"configure","input":{"banner":"Lab Telnet","max_connections":8}}
```

```json
{"operation":"start","input":null}
```

```json
{"operation":"verification.start","input":{"method":"ALL","path":"session"}}
```

## Build, offline assets, and verification

```sh
make images ROLE=telnet_server
make role-assets ROLE=telnet_server
```

The runtime image is `protocol-target-lab/telnet:0.1.0` (`PLAB_TELNET_IMAGE`).
Exact public wheel/sdist URLs, versions, and SHA-256 digests are recorded in
`protocols/telnet/telnet_server/image/dependencies.lock.json`;
`protocols/telnet/telnet_server/image/requirements.lock` enforces pip
`--require-hashes`. The multi-stage Dockerfile installs only from the local
hash-locked wheel directory under `--network=none` and copies complete upstream
sdists, wheels, ISC/MIT/CPython notices, and build recipes into
`/usr/share/doc/protocol-target-lab-telnet/`.

The independent same-image verification client (`client.py`) supports methods
`CONNECT`, `ECHO`, `OPTIONS`, `UNKNOWN_OPTION`, and `ALL` (each run twice;
`ALL` executes 8 checks) on path `session`, with a 3-second per-socket timeout,
30-second total deadline, and 512 KiB report limit.

```sh
python3 -B -m unittest discover -s protocols/telnet/telnet_server/worker -p 'test_*.py'
```
