# SMTP Server (`smtp_server`)

`smtp_server` runs an unmodified `aiosmtpd 1.4.6` (Apache-2.0) RFC 5321 ESMTP target service with optional `STARTTLS` using the repository's shared laboratory TLS certificate (`shared/tls/lab.crt`, `shared/tls/lab.key`), optional/required `AUTH PLAIN` and `AUTH LOGIN`, deterministic response modes, and a bounded in-memory message sink (no disk writes, no outbound mail relay).

## Configuration

| Field | Default | Constraints | Purpose |
| --- | --- | --- | --- |
| `bind_ip` | `"0.0.0.0"` | Unicast IPv4 or `0.0.0.0` | Host bind address |
| `port` | `25` | `1..=65535` | SMTP TCP listener port (ports `< 1024` use minimal `--cap-drop ALL --cap-add NET_BIND_SERVICE`) |
| `hostname` | `"mail.protocol-target-lab.test"` | Valid ASCII DNS hostname (`1..=253` chars) | Server hostname announced in `220` banner and `EHLO` |
| `starttls_enabled` | `true` | Boolean | Enable ESMTP `STARTTLS` upgrade with TLS 1.2+ and `shared/tls/lab.crt` |
| `auth_mode` | `"none"` | `"none" \| "optional" \| "required"` | Control `AUTH PLAIN` / `AUTH LOGIN` advertisement and enforcement |
| `username` | `"labuser"` | `1..=64` printable ASCII chars without whitespace | Test username used when `auth_mode != "none"` |
| `password` | `"labpass"` | `1..=64` printable ASCII chars without whitespace | Test password used when `auth_mode != "none"` (never logged in plaintext) |
| `max_message_bytes` | `65536` | `1024..=1048576` | Maximum message size enforced via `aiosmtpd` `data_size_limit` and `EHLO SIZE` |
| `max_connections` | `32` | `1..=128` | Concurrent active SMTP session limit (excess connections receive `421`) |
| `response_mode` | `"accept"` | `"accept" \| "reject_rcpt" \| "tempfail_data"` | Target reply behavior (`250 OK`, `550 Mailbox unavailable`, or `451 Temporary failure`) |

## Security and Resource Bounds

- **Privileged port boundary**: Ports `< 1024` run with `--user 0:0 --cap-drop ALL --cap-add NET_BIND_SERVICE --ipc private` (never `--privileged`). Ports `>= 1024` run as unprivileged `65532:65532` with `--cap-drop ALL --ipc private`.
- **No persistence or relay**: Message bodies are hashed (`sha256`), counted, and immediately discarded after `DATA`; nothing is saved to disk or forwarded.
- **Credential redaction**: Configured passwords and raw `AUTH` commands are suppressed from library logs, structured stdout JSON events, and verification reports.

## Verification Cases

Built-in verification runs an independent container client (`smtplib`) against the applied target configuration:

- `EHLO`: verifies `220` banner hostname, `EHLO` extensions (`SIZE`, `STARTTLS`, `AUTH`), `NOOP`, and `QUIT`.
- `STARTTLS` (when `starttls_enabled` is `true`): upgrades the session over TLS 1.2+, validates `shared/tls/lab.crt` (`protocol-target-lab.test`), and verifies post-TLS `EHLO`.
- `AUTH` (when `auth_mode` is `"optional"` or `"required"`): verifies invalid credentials return `535`, valid `AUTH PLAIN` and `AUTH LOGIN` return `235`, and (when `required`) unauthenticated `MAIL FROM` returns `530`.
- `MAIL_FLOW`: executes `MAIL FROM` / `RCPT TO` / `DATA` and verifies `250`, `550`, or `451` according to `response_mode`.
- `LIMITS`: verifies `552` rejection for both oversized `MAIL FROM SIZE=<N>` and oversized `DATA` streams.
- `ALL`: executes every verification case applicable to the applied configuration.

## CLI Examples

```bash
plabctl describe smtp_server
plabctl schema smtp_server
plabctl invoke smtp_server --input request.json
plabctl logs smtp_server --follow
```
