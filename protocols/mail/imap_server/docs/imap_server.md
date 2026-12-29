# IMAP Server (`imap_server`)

Managed RFC 3501 IMAP4rev1 target backed by offline-compiled **Dovecot 2.3.21.1**.

## Defaults

- `bind_ip`: `"0.0.0.0"`
- `port`: `143` (`1..65535`)
- `tls_enabled`: `false`
- `tls_port`: `993` (`1..65535`, must differ from `port` when `tls_enabled=true`)
- `username`: `"labmail"`
- `password`: `"labpass"` (redacted from logs, UI, connection metadata, and exported reports)
- `allow_mailbox_write`: `false`
- `max_connections`: `32` (`1..128`)

## CLI Examples

```bash
plabctl describe imap_server
printf '%s\n' '{"operation":"status","input":null}' | plabctl invoke imap_server --input -
printf '%s\n' '{"operation":"configure","input":{"port":11143,"tls_enabled":true,"tls_port":11993}}' | plabctl invoke imap_server --input -
printf '%s\n' '{"operation":"start","input":null}' | plabctl invoke imap_server --input -
printf '%s\n' '{"operation":"verification.start","input":{"method":"ALL","path":"imap"}}' | plabctl invoke imap_server --input -
```
