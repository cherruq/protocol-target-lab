# POP3 Server (`pop_server`)

Managed RFC 1939 POP3 target backed by offline-compiled **Dovecot 2.3.21.1**.

## Defaults

- `bind_ip`: `"0.0.0.0"`
- `port`: `110` (`1..65535`)
- `tls_enabled`: `false`
- `tls_port`: `995` (`1..65535`, must differ from `port` when `tls_enabled=true`)
- `username`: `"labmail"`
- `password`: `"labpass"` (redacted from logs, UI, connection metadata, and exported reports)
- `allow_mailbox_write`: `false`
- `max_connections`: `32` (`1..128`)

## CLI Examples

```bash
plabctl describe pop_server
printf '%s\n' '{"operation":"status","input":null}' | plabctl invoke pop_server --input -
printf '%s\n' '{"operation":"configure","input":{"port":11110,"tls_enabled":true,"tls_port":11995}}' | plabctl invoke pop_server --input -
printf '%s\n' '{"operation":"start","input":null}' | plabctl invoke pop_server --input -
printf '%s\n' '{"operation":"verification.start","input":{"method":"ALL","path":"pop3"}}' | plabctl invoke pop_server --input -
```
