# Mail Protocol Common Runtime (`Dovecot 2.3.21.1`)

The `mail` protocol provides two managed target services sharing a single offline-compiled Dovecot `2.3.21.1` runtime image (`protocol-target-lab/mail:0.1.0`, override key `PLAB_MAIL_IMAGE`):

- **`pop_server`** — RFC 1939 POP3 target (default TCP `110`, optional `STLS` + implicit `POP3S` on `995`).
- **`imap_server`** — RFC 3501 IMAP4rev1 target (default TCP `143`, optional `STARTTLS` + implicit `IMAPS` on `993`).

## Runtime & Security Model

- Built completely offline from the unmodified official upstream archive `dovecot-2.3.21.1.tar.gz` via declarative `build_image` (`protocol-target-lab/mail-build:2.3.21.1`).
- Runs `dovecot -F -c /tmp/plab-mail/dovecot.conf` with login chroot disabled (`chroot =`) and `--cap-drop ALL` plus only the minimal capabilities required by Dovecot (`SETUID`, `SETGID`, `CHOWN`, `DAC_OVERRIDE`, plus `NET_BIND_SERVICE` only when a bound port is `< 1024`). Never uses `--privileged`.
- Ephemeral Maildir seeded in `/tmp/plab-mail` with 2 deterministic synthetic RFC 5322 messages in `INBOX` (plus 1 message in `Archive` for IMAP), reset cleanly on container restart.
- When `allow_mailbox_write` is `false` (default), Dovecot enforces read-only ACL (`* owner lr`) and read-only Maildir permissions (`0555`/`0444`).
- Configured password is written only to the container-private `passwd` file (`0640`) and redacted from logs, UI descriptions, connection metadata, downloaded reports, and `--health` probes.
