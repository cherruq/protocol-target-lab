"""Shared configuration validation, Maildir fixture seeding, and Dovecot config rendering."""
from __future__ import annotations

import ipaddress
import os
from pathlib import Path
import re
from typing import Any

DOVECOT_VERSION = "2.3.21.1"
MAX_CONNECTIONS = 128
MAX_CREDENTIAL_LEN = 64
DEFAULT_WORKDIR = "/tmp/plab-mail"
USERNAME_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$")

CONFIG_KEYS = frozenset(
    {
        "bind_ip",
        "port",
        "tls_enabled",
        "tls_port",
        "username",
        "password",
        "allow_mailbox_write",
        "max_connections",
    }
)

VALID_PROFILES = frozenset({"pop3", "imap"})


def valid_username(value: Any) -> bool:
    return isinstance(value, str) and bool(USERNAME_RE.fullmatch(value))


def valid_password(value: Any) -> bool:
    if not isinstance(value, str) or not (1 <= len(value) <= MAX_CREDENTIAL_LEN):
        return False
    return all(0x21 <= ord(ch) <= 0x7E and ch != ":" for ch in value)


def validate_bind_ip(value: Any) -> str:
    if not isinstance(value, str) or not value or value != value.strip():
        raise ValueError("config.bind_ip: must be a valid IPv4 address without surrounding whitespace")
    try:
        addr = ipaddress.IPv4Address(value)
    except ipaddress.AddressValueError as exc:
        raise ValueError("config.bind_ip: must be a valid IPv4 address") from exc
    if str(addr) != value:
        raise ValueError("config.bind_ip: must use canonical IPv4 notation")
    if addr.is_multicast or str(addr) == "255.255.255.255":
        raise ValueError("config.bind_ip: expected a unicast IPv4 address or 0.0.0.0")
    return value


def validate_port(value: Any, field: str) -> int:
    if type(value) is not int or not (1 <= value <= 65535):
        raise ValueError(f"config.{field}: must be an integer between 1 and 65535")
    return value


def validate_config(raw: Any, profile: str) -> dict[str, Any]:
    if profile not in VALID_PROFILES:
        raise ValueError(f"unsupported mail profile: {profile!r}")
    if not isinstance(raw, dict):
        raise ValueError("config: expected a JSON object")
    unknown = sorted(set(raw.keys()) - CONFIG_KEYS)
    if unknown:
        raise ValueError(f"config: unknown field(s): {', '.join(unknown)}")
    missing = sorted(CONFIG_KEYS - set(raw.keys()))
    if missing:
        raise ValueError(f"config: missing required field(s): {', '.join(missing)}")

    bind_ip = validate_bind_ip(raw["bind_ip"])
    port = validate_port(raw["port"], "port")
    tls_enabled = raw["tls_enabled"]
    if type(tls_enabled) is not bool:
        raise ValueError("config.tls_enabled: must be a boolean")
    tls_port = validate_port(raw["tls_port"], "tls_port")
    if tls_enabled and port == tls_port:
        raise ValueError("config.tls_port: must differ from port when tls_enabled is true")

    username = raw["username"]
    if not valid_username(username):
        raise ValueError(
            "config.username: must be 1..64 characters matching ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$"
        )
    password = raw["password"]
    if not valid_password(password):
        raise ValueError(
            "config.password: must be 1..64 printable ASCII characters without ':' or whitespace"
        )

    allow_mailbox_write = raw["allow_mailbox_write"]
    if type(allow_mailbox_write) is not bool:
        raise ValueError("config.allow_mailbox_write: must be a boolean")

    max_connections = raw["max_connections"]
    if type(max_connections) is not int or not (1 <= max_connections <= MAX_CONNECTIONS):
        raise ValueError(
            f"config.max_connections: must be an integer between 1 and {MAX_CONNECTIONS}"
        )

    return {
        "bind_ip": bind_ip,
        "port": port,
        "tls_enabled": tls_enabled,
        "tls_port": tls_port,
        "username": username,
        "password": password,
        "allow_mailbox_write": allow_mailbox_write,
        "max_connections": max_connections,
    }


def tls_file(name: str) -> Path:
    candidates = [Path("/opt/protocol-target-lab/tls") / name]
    parents = Path(__file__).resolve().parents
    if len(parents) > 4:
        candidates.append(parents[4] / "shared" / "tls" / name)
    for path in candidates:
        if path.is_file():
            return path
    raise FileNotFoundError(f"shared lab TLS asset not found: {name}")


def seeded_inbox_messages(username: str) -> list[tuple[str, bytes]]:
    """Return 2 deterministic RFC 5322 synthetic messages for INBOX."""
    msg1 = (
        "From: noreply@protocol-target-lab.test\r\n"
        f"To: {username}@protocol-target-lab.test\r\n"
        "Subject: Protocol Target Lab Welcome (Message 1)\r\n"
        "Date: Mon, 01 Jan 2024 00:00:00 +0000\r\n"
        "Message-ID: <plab-mail-fixture-1@protocol-target-lab.test>\r\n"
        "MIME-Version: 1.0\r\n"
        "Content-Type: text/plain; charset=utf-8\r\n"
        "\r\n"
        "Deterministic synthetic fixture message 1 for Protocol Target Lab mail testing.\r\n"
    ).encode("utf-8")
    msg2 = (
        "From: monitor@protocol-target-lab.test\r\n"
        f"To: {username}@protocol-target-lab.test\r\n"
        "Subject: Protocol Target Lab Status (Message 2)\r\n"
        "Date: Tue, 02 Jan 2024 00:00:00 +0000\r\n"
        "Message-ID: <plab-mail-fixture-2@protocol-target-lab.test>\r\n"
        "MIME-Version: 1.0\r\n"
        "Content-Type: text/plain; charset=utf-8\r\n"
        "\r\n"
        "Deterministic synthetic fixture message 2 containing RFC 5322 headers and body text.\r\n"
    ).encode("utf-8")
    return [
        ("1704067200.M000001P1000.plab,S={}:2,".format(len(msg1)), msg1),
        ("1704153600.M000002P1000.plab,S={}:2,".format(len(msg2)), msg2),
    ]


def seeded_archive_messages(username: str) -> list[tuple[str, bytes]]:
    """Return 1 deterministic RFC 5322 synthetic message for IMAP Archive folder."""
    msg = (
        "From: archive@protocol-target-lab.test\r\n"
        f"To: {username}@protocol-target-lab.test\r\n"
        "Subject: Protocol Target Lab Archived Notice\r\n"
        "Date: Wed, 03 Jan 2024 00:00:00 +0000\r\n"
        "Message-ID: <plab-mail-archive-1@protocol-target-lab.test>\r\n"
        "MIME-Version: 1.0\r\n"
        "Content-Type: text/plain; charset=utf-8\r\n"
        "\r\n"
        "Deterministic archived synthetic fixture message for IMAP folder verification.\r\n"
    ).encode("utf-8")
    return [
        ("1704240000.M000003P1000.plab,S={}:2,S".format(len(msg)), msg),
    ]


def render_passwd_file(username: str, password: str) -> str:
    """Render a Dovecot passwd-file entry (no ':' allowed in username/password)."""
    if not valid_username(username) or not valid_password(password):
        raise ValueError("invalid credentials for passwd-file")
    return f"{username}:{{PLAIN}}{password}\n"


def render_dovecot_conf(
    cfg: dict[str, Any],
    profile: str,
    workdir: str | Path = DEFAULT_WORKDIR,
    cert_path: str | Path | None = None,
    key_path: str | Path | None = None,
) -> str:
    """Render a self-contained Dovecot 2.3 configuration without chroot."""
    validated = validate_config(cfg, profile)
    base = Path(workdir)
    bind_ip = validated["bind_ip"]
    port = validated["port"]
    tls_enabled = validated["tls_enabled"]
    tls_port = validated["tls_port"]
    allow_write = validated["allow_mailbox_write"]
    max_conn = validated["max_connections"]
    process_limit = max(max_conn + 16, 64)

    lines: list[str] = [
        f"protocols = {profile}",
        f"listen = {bind_ip}",
        f"base_dir = {base / 'run'}",
        f"state_dir = {base / 'state'}",
        "default_internal_user = dovecot",
        "default_login_user = dovenull",
        "log_path = /dev/stderr",
        "info_log_path = /dev/stdout",
        "debug_log_path = /dev/stderr",
        "auth_mechanisms = plain login",
        "disable_plaintext_auth = no",
        f"default_process_limit = {process_limit}",
        f"mail_max_userip_connections = {max_conn}",
        f"mail_location = maildir:{base / 'mail' / '%u' / 'Maildir'}:INDEX={base / 'index' / '%u'}:CONTROL={base / 'control' / '%u'}",
        "mail_uid = vmail",
        "mail_gid = vmail",
        "first_valid_uid = 1000",
        "first_valid_gid = 1000",
        "pop3_uidl_format = %08Xu%08Xv",
        "login_greeting = Dovecot Protocol Target Lab ready.",
    ]

    if tls_enabled:
        if cert_path is None:
            cert_path = tls_file("lab.crt")
        if key_path is None:
            key_path = tls_file("lab.key")
        lines.extend(
            [
                "ssl = yes",
                f"ssl_cert = <{cert_path}",
                f"ssl_key = <{key_path}",
                "ssl_min_protocol = TLSv1.2",
                "ssl_prefer_server_ciphers = yes",
            ]
        )
    else:
        lines.append("ssl = no")

    if not allow_write:
        lines.extend(
            [
                "mail_plugins = $mail_plugins acl",
                "plugin {",
                f"  acl = vfile:{base / 'global-acls'}",
                "}",
            ]
        )
        if profile == "pop3":
            lines.append("pop3_no_flag_updates = yes")

    lines.extend(
        [
            "passdb {",
            "  driver = passwd-file",
            f"  args = scheme=PLAIN {base / 'passwd'}",
            "}",
            "userdb {",
            "  driver = static",
            f"  args = uid=vmail gid=vmail home={base / 'mail' / '%u'}",
            "}",
            "namespace inbox {",
            "  inbox = yes",
            "  separator = /",
            "  mailbox Archive {",
            "    auto = subscribe",
            "  }",
            "}",
            "service anvil {",
            "  chroot =",
            "}",
            "service auth {",
            "  chroot =",
            "}",
            "service stats {",
            "  chroot =",
            "  unix_listener stats-reader {",
            "    user = vmail",
            "    group = vmail",
            "    mode = 0660",
            "  }",
            "  unix_listener stats-writer {",
            "    user = vmail",
            "    group = vmail",
            "    mode = 0660",
            "  }",
            "}",
        ]
    )

    if profile == "pop3":
        lines.extend(
            [
                "service pop3-login {",
                "  chroot =",
                "  service_count = 1",
                f"  process_limit = {max_conn}",
                "  inet_listener pop3 {",
                f"    address = {bind_ip}",
                f"    port = {port}",
                "  }",
                "  inet_listener pop3s {",
                f"    address = {bind_ip}",
                f"    port = {tls_port if tls_enabled else 0}",
                "    ssl = yes",
                "  }",
                "}",
                "service pop3 {",
                f"  process_limit = {max_conn}",
                "}",
            ]
        )
    else:
        lines.extend(
            [
                "service imap-login {",
                "  chroot =",
                "  service_count = 1",
                f"  process_limit = {max_conn}",
                "  inet_listener imap {",
                f"    address = {bind_ip}",
                f"    port = {port}",
                "  }",
                "  inet_listener imaps {",
                f"    address = {bind_ip}",
                f"    port = {tls_port if tls_enabled else 0}",
                "    ssl = yes",
                "  }",
                "}",
                "service imap {",
                f"  process_limit = {max_conn}",
                "}",
            ]
        )

    return "\n".join(lines) + "\n"


def prepare_runtime_dir(
    cfg: dict[str, Any],
    profile: str,
    workdir: str | Path = DEFAULT_WORKDIR,
    *,
    vmail_uid: int | None = None,
    vmail_gid: int | None = None,
    dovecot_uid: int | None = None,
    dovecot_gid: int | None = None,
    cert_path: str | Path | None = None,
    key_path: str | Path | None = None,
) -> Path:
    """Create ephemeral Dovecot runtime tree, passwd-file, ACLs, and seeded Maildir."""
    validated = validate_config(cfg, profile)
    base = Path(workdir)
    if base.exists():
        # Clean previous ephemeral tree safely (resetting permissions first so rmtree succeeds).
        for root, dirs, files in os.walk(base):
            try:
                os.chmod(root, 0o700)
            except OSError:
                pass
            for d in dirs:
                try:
                    os.chmod(os.path.join(root, d), 0o700)
                except OSError:
                    pass
            for f in files:
                try:
                    os.chmod(os.path.join(root, f), 0o600)
                except OSError:
                    pass
        import shutil
        shutil.rmtree(base)

    base.mkdir(parents=True, exist_ok=True)
    os.chmod(base, 0o755)
    run_dir = base / "run"
    state_dir = base / "state"
    mail_root = base / "mail"
    user_home = mail_root / validated["username"]
    maildir = user_home / "Maildir"
    archive_dir = maildir / ".Archive"
    control_root = base / "control"
    user_control = control_root / validated["username"]
    index_root = base / "index"
    user_index = index_root / validated["username"]

    for d in (
        run_dir,
        state_dir,
        mail_root,
        user_home,
        maildir,
        maildir / "cur",
        maildir / "new",
        maildir / "tmp",
        archive_dir,
        archive_dir / "cur",
        archive_dir / "new",
        archive_dir / "tmp",
        control_root,
        user_control,
        index_root,
        user_index,
    ):
        d.mkdir(parents=True, exist_ok=True)
        os.chmod(d, 0o755)

    (archive_dir / "maildirfolder").write_bytes(b"")
    (maildir / "subscriptions").write_text("Archive\n", encoding="utf-8")

    for filename, payload in seeded_inbox_messages(validated["username"]):
        (maildir / "cur" / filename).write_bytes(payload)
    for filename, payload in seeded_archive_messages(validated["username"]):
        (archive_dir / "cur" / filename).write_bytes(payload)

    passwd_path = base / "passwd"
    passwd_path.write_text(
        render_passwd_file(validated["username"], validated["password"]),
        encoding="utf-8",
    )
    os.chmod(passwd_path, 0o640)
    if dovecot_uid is not None and dovecot_gid is not None:
        os.chown(passwd_path, 0, dovecot_gid)

    global_acls = base / "global-acls"
    # Workaround: Dovecot's POP3 `client_update_mails()` silently returns +OK on QUIT when
    # `mailbox_is_readonly()` is true (no write rights at all). Giving POP3 `lrw` without
    # `e` (expunge) or `i` (insert) plus `pop3_no_flag_updates = yes` keeps `DELE` blocked
    # by `acl_mail_expunge()` with an explicit `-ERR [SYS/PERM] Permission denied` on QUIT
    # while preserving all seeded messages. IMAP uses strict `* owner lr` so APPEND/STORE/
    # EXPUNGE all fail immediately with `NO [NOPERM]`. Do NOT collapse POP3 to `lr` without
    # re-verifying POP3 read-only DELE rejection.
    acl_rule = "* owner lrw\n" if profile == "pop3" else "* owner lr\n"
    global_acls.write_text(acl_rule, encoding="utf-8")
    os.chmod(global_acls, 0o644)

    allow_write = validated["allow_mailbox_write"]
    if vmail_uid is not None and vmail_gid is not None:
        # Always chmod before chown so CAP_FOWNER is not needed when dropping capabilities.
        os.chmod(user_control, 0o700)
        os.chown(user_control, vmail_uid, vmail_gid)
        os.chmod(user_index, 0o700)
        os.chown(user_index, vmail_uid, vmail_gid)
        if allow_write or profile == "pop3":
            for root, _dirs, files in os.walk(user_home, topdown=False):
                for f in files:
                    p = os.path.join(root, f)
                    os.chmod(p, 0o600 if allow_write else 0o444)
                    os.chown(p, vmail_uid, vmail_gid)
                os.chmod(root, 0o700)
                os.chown(root, vmail_uid, vmail_gid)
        else:
            # Read-only IMAP Maildir owned by root:root (0555 dirs / 0444 files) in addition to ACL `lr`.
            for root, _dirs, files in os.walk(maildir, topdown=False):
                for f in files:
                    p = os.path.join(root, f)
                    os.chmod(p, 0o444)
                    os.chown(p, 0, 0)
                os.chmod(root, 0o555)
                os.chown(root, 0, 0)
            os.chmod(user_home, 0o555)
            os.chown(user_home, 0, 0)
    elif not allow_write:
        # Host unit-test fallback without root chown.
        for root, dirs, files in os.walk(maildir):
            for f in files:
                os.chmod(os.path.join(root, f), 0o444)
            for d in dirs:
                os.chmod(os.path.join(root, d), 0o555)
        os.chmod(maildir, 0o555)

    conf_path = base / "dovecot.conf"
    conf_path.write_text(
        render_dovecot_conf(
            validated,
            profile,
            workdir=base,
            cert_path=cert_path,
            key_path=key_path,
        ),
        encoding="utf-8",
    )
    os.chmod(conf_path, 0o644)
    return conf_path
