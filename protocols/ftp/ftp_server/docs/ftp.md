# FTP Server (`ftp_server`)

`ftp_server` runs an unmodified `pyftpdlib 2.2.0` (MIT) RFC 959 FTP target service backed by a deterministic in-container ephemeral fixture tree (`README.txt`, `sample.bin`, `pub/hello.txt`), configurable passive data port range (`PASV`), optional NAT `masquerade_address`, optional read-only anonymous access, and optional quota-bounded authenticated write support.

## Configuration

| Field | Default | Constraints | Purpose |
| --- | --- | --- | --- |
| `bind_ip` | `"0.0.0.0"` | Unicast IPv4 or `0.0.0.0` | Host bind address |
| `port` | `21` | `1..=65535` (disjoint from passive range) | FTP control TCP port (ports `< 1024` use minimal `--cap-drop ALL --cap-add NET_BIND_SERVICE`) |
| `passive_port_start` | `21100` | `1024..=65535` | Start of `PASV` data port range |
| `passive_port_end` | `21119` | `1024..=65535`, `start <= end`, span `1..=64` | End of `PASV` data port range |
| `masquerade_address` | `""` | Empty or unicast IPv4 (non-`0.0.0.0`) | Optional NAT IPv4 advertised in `227 Entering Passive Mode` |
| `banner` | `"Protocol Target Lab FTP ready."` | `1..=128` printable ASCII chars without CR/LF | Custom `220` welcome banner |
| `anonymous_enabled` | `true` | Boolean | Allow read-only anonymous login (`anonymous`) |
| `allow_write` | `false` | Boolean | Allow authenticated `STOR`/`APPE`/`DELE`/`MKD`/`RMD`/`RNFR`/`RNTO` inside the isolated temp root |
| `username` | `"labftp"` | `1..=64` visible ASCII chars (`!= "anonymous"`) | Authenticated test username |
| `password` | `"labpass"` | `1..=64` visible ASCII chars | Authenticated test password (strictly redacted from logs and reports) |
| `max_file_bytes` | `65536` | `1024..=1048576` | Per-file upload limit enforced during transfer (`552` on exceed) |
| `max_connections` | `32` | `1..=128` | Concurrent active FTP session limit (`421` on exceed) |

## Security and Resource Bounds

- **Privileged port boundary**: Control ports `< 1024` run with `--user 0:0 --cap-drop ALL --cap-add NET_BIND_SERVICE --ipc private` (never `--privileged`). Control ports `>= 1024` run as unprivileged `65532:65532` with `--cap-drop ALL --ipc private`.
- **Isolated ephemeral storage & quotas**: Every start creates a fresh container-local temporary root directory seeded with deterministic read fixtures (`README.txt`, `sample.bin`, `pub/hello.txt`) and cleans it up on stop. Host directories are never mounted. When `allow_write` is enabled, uploads enforce `max_file_bytes`, total root byte quota, and maximum entry count: byte-quota violations (`max_file_bytes` or total root byte quota) return RFC 959 `552` and roll back/clean up partial writes (restoring pre-existing files to their prior size or unlinking newly created partials), while entry-count quota violations return `550` (`STOR` new file / `MKD`) or `450` (`STOU`).
- **Credential redaction**: Configured passwords and `PASS` arguments are redacted from structured JSON logs, health probe invocations, UI summaries, and exported verification reports.

## Verification Cases

Built-in verification runs an independent container client (`ftplib.FTP`) against the applied target configuration:

- `BANNER_LOGIN`: verifies `220` banner text, authenticated login, `SYST`/`PWD`/`NOOP`/`QUIT`, and anonymous login when `anonymous_enabled` is `true`.
- `LIST_RETR`: verifies `NLST`/`LIST` fixture discovery and exact byte contents of `README.txt`, `pub/hello.txt`, and `sample.bin`.
- `PASV_DATA`: sends explicit `PASV`, asserts the returned port lies within `[passive_port_start, passive_port_end]` (and IP matches `masquerade_address` when configured), and transfers `README.txt` over the passive data channel.
- `AUTH_REJECT`: verifies invalid passwords return `530`, anonymous login returns `530` when `anonymous_enabled` is `false`, and `STOR` returns `550` when `allow_write` is `false`.
- `WRITE_ROUNDTRIP` (available only when `allow_write` is `true`): verifies `STOR` -> `RETR` byte equality -> `DELE` cleanup, plus oversized `STOR` (`> max_file_bytes`) rejection (`552`) and partial file cleanup.
- `ALL`: executes the full read-only suite (`BANNER_LOGIN`, `LIST_RETR`, `PASV_DATA`, `AUTH_REJECT`).

## CLI Examples

```bash
plabctl describe ftp_server
plabctl schema ftp_server
plabctl invoke ftp_server --input request.json
plabctl logs ftp_server --follow
```
