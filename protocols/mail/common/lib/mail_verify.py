#!/usr/bin/env python3
"""Independent bounded POP3 (RFC 1939) & IMAP4rev1 (RFC 3501) verification client using stdlib poplib/imaplib."""
from __future__ import annotations

import argparse
import imaplib
import json
import poplib
import signal
import socket
import ssl
import sys
import time
from typing import Any, Callable, TypeVar

from mail_config import tls_file, validate_config

POP3_METHODS = ("BANNER_LOGIN", "LIST_RETR", "AUTH_REJECT", "TLS", "WRITE_ROUNDTRIP", "ALL")
IMAP_METHODS = ("BANNER_LOGIN", "LIST_FETCH", "AUTH_REJECT", "TLS", "WRITE_ROUNDTRIP", "ALL")
SOCKET_TIMEOUT = 5.0
DEADLINE_SECONDS = 30.0
TLS_SERVER_NAME = "protocol-target-lab.test"
SINGLE_CONN_RETRY_SLEEP = 0.075
SINGLE_CONN_MAX_RETRIES = 20

T = TypeVar("T")


class Parser(argparse.ArgumentParser):
    def error(self, message: str) -> None:
        raise ValueError(message)


class LabPop3Ssl(poplib.POP3_SSL):
    """POP3_SSL subclass verifying against the shared lab certificate CN/SAN."""

    def _create_socket(self, timeout):
        raw = socket.create_connection((self.host, self.port), timeout)
        try:
            return self.context.wrap_socket(raw, server_hostname=TLS_SERVER_NAME)
        except Exception:
            raw.close()
            raise


class LabImap4Ssl(imaplib.IMAP4_SSL):
    """IMAP4_SSL subclass verifying against the shared lab certificate CN/SAN."""

    def _create_socket(self, timeout):
        raw = socket.create_connection((self.host, self.port), timeout)
        try:
            return self.ssl_context.wrap_socket(raw, server_hostname=TLS_SERVER_NAME)
        except Exception:
            raw.close()
            raise


def remaining(deadline: float) -> float:
    left = deadline - time.monotonic()
    if left <= 0:
        raise TimeoutError("overall mail verification deadline exceeded (30 seconds)")
    return min(SOCKET_TIMEOUT, left)


def make_client_tls_context() -> ssl.SSLContext:
    ctx = ssl.create_default_context(cafile=str(tls_file("lab.crt")))
    ctx.minimum_version = ssl.TLSVersion.TLSv1_2
    return ctx


def scrub_text(text: str, secret: str) -> str:
    if secret and secret in text:
        return text.replace(secret, "[REDACTED]")
    return text


def run_check(
    name: str,
    request_summary: dict[str, object],
    fn: Callable[[], dict[str, object]],
    secret: str = "",
) -> dict[str, object]:
    started = time.monotonic()
    result: dict[str, object] = {
        "name": name,
        "passed": False,
        "request": request_summary,
        "response": {},
    }
    try:
        result["response"] = fn()
        result["passed"] = True
    except Exception as exc:  # noqa: BLE001
        result["error"] = scrub_text(str(exc), secret)[:512]
    result["seconds"] = round(time.monotonic() - started, 6)
    return result


def _decode(raw: bytes | str) -> str:
    if isinstance(raw, bytes):
        return raw.decode("utf-8", errors="replace")
    return str(raw)


def _wrong_password(password: str) -> str:
    """Return a fixed invalid-auth sentinel completely independent of the real password."""
    sentinel = "plab-invalid-auth-probe-1"
    return "plab-invalid-auth-probe-2" if password == sentinel else sentinel


def _is_transient_single_conn_error(exc: BaseException) -> bool:
    """Detect transient Dovecot anvil/process_limit contention when max_connections == 1."""
    msg = _decode(exc.args[0]) if exc.args else str(exc)
    lower = msg.lower()
    if "maximum number of connections" in lower or "eof" in lower:
        return True
    return isinstance(exc, (ConnectionResetError, BrokenPipeError, EOFError))


def _with_single_conn_retry(
    config: dict[str, Any], deadline: float, fn: Callable[[], T]
) -> T:
    """Retry rapid sequential reconnects only when max_connections == 1."""
    if int(config["max_connections"]) != 1:
        return fn()
    last_exc: Exception | None = None
    for attempt in range(SINGLE_CONN_MAX_RETRIES + 1):
        try:
            return fn()
        except (poplib.error_proto, imaplib.IMAP4.error, OSError) as exc:
            if not _is_transient_single_conn_error(exc) or attempt >= SINGLE_CONN_MAX_RETRIES:
                raise
            last_exc = exc
            left = deadline - time.monotonic()
            if left <= SINGLE_CONN_RETRY_SLEEP:
                raise
            time.sleep(SINGLE_CONN_RETRY_SLEEP)
    assert last_exc is not None
    raise last_exc


# ---------------------------------------------------------------------------
# POP3 (RFC 1939) Checks
# ---------------------------------------------------------------------------

def _pop3_close(conn: poplib.POP3) -> None:
    try:
        if getattr(conn, "sock", None) is not None:
            conn.quit()
    except Exception:
        pass
    try:
        conn.close()
    except Exception:
        pass


def pop3_health_checks(
    host: str, port: int, config: dict[str, Any], deadline: float
) -> list[dict[str, object]]:
    tls_enabled = bool(config["tls_enabled"])
    tls_port = int(config["tls_port"])
    checks: list[dict[str, object]] = []

    def _plain_probe() -> dict[str, object]:
        def _once() -> dict[str, object]:
            conn = poplib.POP3(host, port, timeout=remaining(deadline))
            try:
                welcome = _decode(conn.getwelcome())
                if not welcome.startswith("+OK"):
                    raise ValueError(f"unexpected POP3 banner: {welcome!r}")
                capa = {k: list(v) for k, v in conn.capa().items()}
                has_stls = "STLS" in capa
                if has_stls != tls_enabled:
                    raise ValueError(f"POP3 CAPA STLS={has_stls} != tls_enabled={tls_enabled}")
                quit_reply = _decode(conn.quit())
                return {
                    "banner": welcome[:256],
                    "capabilities": sorted(capa.keys()),
                    "stls_advertised": has_stls,
                    "quit_reply": quit_reply[:128],
                }
            finally:
                _pop3_close(conn)

        return _with_single_conn_retry(config, deadline, _once)

    checks.append(
        run_check(
            "HEALTH/pop3-banner-capa",
            {"protocol": "pop3", "host": host, "port": port},
            _plain_probe,
        )
    )

    if tls_enabled:
        def _pop3s_probe() -> dict[str, object]:
            def _once() -> dict[str, object]:
                conn = LabPop3Ssl(
                    host,
                    tls_port,
                    timeout=remaining(deadline),
                    context=make_client_tls_context(),
                )
                try:
                    if not isinstance(conn.sock, ssl.SSLSocket):
                        raise ValueError("POP3S socket is not SSLSocket")
                    tls_version = conn.sock.version()
                    welcome = _decode(conn.getwelcome())
                    if not welcome.startswith("+OK"):
                        raise ValueError(f"unexpected POP3S banner: {welcome!r}")
                    capa = {k: list(v) for k, v in conn.capa().items()}
                    quit_reply = _decode(conn.quit())
                    return {
                        "tls_port": tls_port,
                        "tls_version": tls_version,
                        "verified_server_name": TLS_SERVER_NAME,
                        "banner": welcome[:256],
                        "capabilities": sorted(capa.keys()),
                        "quit_reply": quit_reply[:128],
                    }
                finally:
                    _pop3_close(conn)

            return _with_single_conn_retry(config, deadline, _once)

        checks.append(
            run_check(
                "HEALTH/pop3s-tls-handshake",
                {"protocol": "pop3s", "host": host, "tls_port": tls_port, "server_name": TLS_SERVER_NAME},
                _pop3s_probe,
            )
        )
    return checks


def pop3_check_banner_login(
    host: str, port: int, config: dict[str, Any], deadline: float
) -> dict[str, object]:
    username = str(config["username"])
    password = str(config["password"])
    tls_enabled = bool(config["tls_enabled"])

    def _run() -> dict[str, object]:
        def _once() -> dict[str, object]:
            conn = poplib.POP3(host, port, timeout=remaining(deadline))
            try:
                welcome = _decode(conn.getwelcome())
                if not welcome.startswith("+OK"):
                    raise ValueError(f"expected +OK banner, got {welcome!r}")
                capa = {k: list(v) for k, v in conn.capa().items()}
                if ("STLS" in capa) != tls_enabled:
                    raise ValueError(
                        f"CAPA STLS={'STLS' in capa} != tls_enabled={tls_enabled}"
                    )
                user_reply = _decode(conn.user(username))
                pass_reply = _decode(conn.pass_(password))
                if not pass_reply.startswith("+OK"):
                    raise ValueError(f"PASS did not return +OK: {pass_reply!r}")
                msg_count, octets = conn.stat()
                if msg_count != 2:
                    raise ValueError(f"expected 2 seeded INBOX messages in STAT, got {msg_count}")
                quit_reply = _decode(conn.quit())
                return {
                    "banner": welcome[:256],
                    "capabilities": sorted(capa.keys()),
                    "user_reply": user_reply[:128],
                    "authenticated": True,
                    "stat_messages": msg_count,
                    "stat_octets": octets,
                    "quit_reply": quit_reply[:128],
                }
            finally:
                _pop3_close(conn)

        return _with_single_conn_retry(config, deadline, _once)

    return run_check(
        "BANNER_LOGIN/pop3-auth-and-stat",
        {"command": "CAPA/USER/PASS/STAT/QUIT", "host": host, "port": port, "username": username},
        _run,
        secret=password,
    )


def pop3_check_list_retr(
    host: str, port: int, config: dict[str, Any], deadline: float
) -> dict[str, object]:
    username = str(config["username"])
    password = str(config["password"])

    def _run() -> dict[str, object]:
        def _once() -> dict[str, object]:
            conn = poplib.POP3(host, port, timeout=remaining(deadline))
            try:
                conn.user(username)
                conn.pass_(password)
                _, list_lines, _ = conn.list()
                if len(list_lines) != 2:
                    raise ValueError(f"expected 2 entries from LIST, got {len(list_lines)}")
                _, uidl_lines, _ = conn.uidl()
                if len(uidl_lines) != 2:
                    raise ValueError(f"expected 2 entries from UIDL, got {len(uidl_lines)}")
                _, top_lines, _ = conn.top(1, 0)
                top_text = "\n".join(_decode(line) for line in top_lines)
                if "Subject:" not in top_text:
                    raise ValueError("TOP 1 0 response missing Subject header")
                retrieved_subjects: list[str] = []
                for idx in (1, 2):
                    _, lines, _ = conn.retr(idx)
                    body = "\n".join(_decode(line) for line in lines)
                    if f"fixture message {idx}" not in body:
                        raise ValueError(f"RETR {idx} missing expected synthetic fixture marker")
                    subj = next((l for l in body.splitlines() if l.startswith("Subject:")), "")
                    retrieved_subjects.append(subj)
                conn.quit()
                return {
                    "list_count": len(list_lines),
                    "uidl_count": len(uidl_lines),
                    "top_header_lines": len(top_lines),
                    "retrieved_subjects": retrieved_subjects,
                }
            finally:
                _pop3_close(conn)

        return _with_single_conn_retry(config, deadline, _once)

    return run_check(
        "LIST_RETR/pop3-list-uidl-top-retr",
        {"command": "LIST/UIDL/TOP/RETR", "host": host, "port": port, "username": username},
        _run,
        secret=password,
    )


def pop3_check_auth_reject(
    host: str, port: int, config: dict[str, Any], deadline: float
) -> list[dict[str, object]]:
    username = str(config["username"])
    password = str(config["password"])
    allow_write = bool(config["allow_mailbox_write"])
    checks: list[dict[str, object]] = []

    def _bad_auth() -> dict[str, object]:
        def _once() -> dict[str, object]:
            conn = poplib.POP3(host, port, timeout=remaining(deadline))
            try:
                conn.user(username)
                try:
                    conn.pass_(_wrong_password(password))
                except poplib.error_proto as exc:
                    msg = _decode(exc.args[0]) if exc.args else str(exc)
                    if "maximum number of connections" in msg.lower():
                        raise
                    if not msg.startswith("-ERR"):
                        raise ValueError(f"expected -ERR on bad password, got {msg!r}") from exc
                    return {"rejected": True, "reply": msg[:128]}
                raise ValueError("POP3 unexpectedly accepted invalid password")
            finally:
                _pop3_close(conn)

        return _with_single_conn_retry(config, deadline, _once)

    checks.append(
        run_check(
            "AUTH_REJECT/pop3-invalid-password",
            {"command": "USER/PASS(invalid)", "username": username, "expect": "-ERR"},
            _bad_auth,
            secret=password,
        )
    )

    if not allow_write:
        def _readonly_dele() -> dict[str, object]:
            def _attempt_dele() -> tuple[bool, str]:
                conn = poplib.POP3(host, port, timeout=remaining(deadline))
                dele_rejected = False
                dele_reply = ""
                try:
                    conn.user(username)
                    conn.pass_(password)
                    try:
                        dele_reply = _decode(conn.dele(1))
                    except poplib.error_proto as exc:
                        dele_rejected = True
                        dele_reply = _decode(exc.args[0]) if exc.args else str(exc)
                    if not dele_rejected:
                        # Dovecot rejects read-only POP3 expunge on QUIT via ACL (-ERR [SYS/PERM]).
                        try:
                            quit_reply = _decode(conn.quit())
                        except poplib.error_proto as exc:
                            dele_rejected = True
                            dele_reply = _decode(exc.args[0]) if exc.args else str(exc)
                        else:
                            dele_reply = quit_reply
                    return dele_rejected, dele_reply
                finally:
                    _pop3_close(conn)

            def _verify_intact() -> int:
                verify_conn = poplib.POP3(host, port, timeout=remaining(deadline))
                try:
                    verify_conn.user(username)
                    verify_conn.pass_(password)
                    count, _ = verify_conn.stat()
                    verify_conn.quit()
                    return count
                finally:
                    _pop3_close(verify_conn)

            dele_rejected, dele_reply = _with_single_conn_retry(config, deadline, _attempt_dele)
            count = _with_single_conn_retry(config, deadline, _verify_intact)
            if not dele_rejected:
                raise ValueError(
                    f"allow_mailbox_write=false expected DELE 1 rejection, got {dele_reply!r}"
                )
            if count != 2:
                raise ValueError(
                    f"read-only POP3 mailbox was modified: expected 2 messages, found {count}"
                )
            return {
                "write_blocked": True,
                "reply": dele_reply[:128],
                "remaining_messages": count,
            }

        checks.append(
            run_check(
                "AUTH_REJECT/pop3-readonly-dele-blocked",
                {"command": "DELE 1 (allow_mailbox_write=false)", "expect": "-ERR"},
                _readonly_dele,
                secret=password,
            )
        )

    return checks


def pop3_check_tls(
    host: str, port: int, config: dict[str, Any], deadline: float
) -> list[dict[str, object]]:
    username = str(config["username"])
    password = str(config["password"])
    tls_port = int(config["tls_port"])
    checks: list[dict[str, object]] = []

    def _stls() -> dict[str, object]:
        def _once() -> dict[str, object]:
            conn = poplib.POP3(host, port, timeout=remaining(deadline))
            try:
                capa_before = conn.capa()
                if "STLS" not in capa_before:
                    raise ValueError("POP3 CAPA did not advertise STLS")
                # Set host to the shared lab certificate CN/SAN so strict hostname verification runs.
                conn.host = TLS_SERVER_NAME
                stls_reply = _decode(conn.stls(context=make_client_tls_context()))
                if not isinstance(conn.sock, ssl.SSLSocket):
                    raise ValueError("POP3 socket was not upgraded to SSLSocket")
                tls_version = conn.sock.version()
                cipher = conn.sock.cipher()
                capa_after = conn.capa()
                if "STLS" in capa_after:
                    raise ValueError("STLS must not be advertised after TLS upgrade")
                conn.user(username)
                conn.pass_(password)
                count, _ = conn.stat()
                if count != 2:
                    raise ValueError(f"expected 2 messages over STLS, got {count}")
                conn.quit()
                return {
                    "mode": "STLS",
                    "port": port,
                    "stls_reply": stls_reply[:128],
                    "tls_version": tls_version,
                    "cipher": cipher[0] if cipher else None,
                    "verified_server_name": TLS_SERVER_NAME,
                    "stat_messages": count,
                }
            finally:
                _pop3_close(conn)

        return _with_single_conn_retry(config, deadline, _once)

    def _pop3s() -> dict[str, object]:
        def _once() -> dict[str, object]:
            conn = LabPop3Ssl(
                host,
                tls_port,
                timeout=remaining(deadline),
                context=make_client_tls_context(),
            )
            try:
                if not isinstance(conn.sock, ssl.SSLSocket):
                    raise ValueError("POP3S socket is not SSLSocket")
                tls_version = conn.sock.version()
                cipher = conn.sock.cipher()
                welcome = _decode(conn.getwelcome())
                conn.user(username)
                conn.pass_(password)
                count, _ = conn.stat()
                if count != 2:
                    raise ValueError(f"expected 2 messages over POP3S, got {count}")
                conn.quit()
                return {
                    "mode": "POP3S",
                    "tls_port": tls_port,
                    "banner": welcome[:256],
                    "tls_version": tls_version,
                    "cipher": cipher[0] if cipher else None,
                    "verified_server_name": TLS_SERVER_NAME,
                    "stat_messages": count,
                }
            finally:
                _pop3_close(conn)

        return _with_single_conn_retry(config, deadline, _once)

    checks.append(
        run_check(
            "TLS/pop3-explicit-stls",
            {"mode": "STLS", "host": host, "port": port, "server_name": TLS_SERVER_NAME},
            _stls,
            secret=password,
        )
    )
    checks.append(
        run_check(
            "TLS/pop3s-implicit-tls",
            {"mode": "POP3S", "host": host, "tls_port": tls_port, "server_name": TLS_SERVER_NAME},
            _pop3s,
            secret=password,
        )
    )
    return checks


def pop3_check_write_roundtrip(
    host: str, port: int, config: dict[str, Any], deadline: float
) -> dict[str, object]:
    username = str(config["username"])
    password = str(config["password"])

    def _run() -> dict[str, object]:
        def _once() -> dict[str, object]:
            conn = poplib.POP3(host, port, timeout=remaining(deadline))
            deleted = False
            reset = False
            try:
                conn.user(username)
                conn.pass_(password)
                before_count, _ = conn.stat()
                if before_count != 2:
                    raise ValueError(f"expected 2 messages before DELE, got {before_count}")
                dele_reply = _decode(conn.dele(1))
                deleted = True
                if not dele_reply.startswith("+OK"):
                    raise ValueError(f"DELE 1 did not return +OK: {dele_reply!r}")
                mid_count, _ = conn.stat()
                if mid_count != 1:
                    raise ValueError(f"expected STAT=1 after DELE 1, got {mid_count}")
                rset_reply = _decode(conn.rset())
                if not rset_reply.startswith("+OK"):
                    raise ValueError(f"RSET did not return +OK: {rset_reply!r}")
                reset = True
                restored_count, _ = conn.stat()
                if restored_count != 2:
                    raise ValueError(f"expected STAT=2 after RSET, got {restored_count}")
                conn.quit()
                return {
                    "before_count": before_count,
                    "after_dele_count": mid_count,
                    "after_rset_count": restored_count,
                    "dele_reply": dele_reply[:128],
                    "rset_reply": rset_reply[:128],
                }
            finally:
                # RFC 1939: disconnecting WITHOUT sending QUIT aborts the transaction and rolls
                # back any marked DELE; sending QUIT after DELE without a successful RSET would
                # enter UPDATE state and permanently delete seeded fixture message 1. Do NOT
                # replace this guard with an unconditional `_pop3_close(conn)`.
                if deleted and not reset:
                    try:
                        conn.close()
                    except Exception:
                        pass
                else:
                    _pop3_close(conn)

        return _with_single_conn_retry(config, deadline, _once)

    return run_check(
        "WRITE_ROUNDTRIP/pop3-dele-rset",
        {"command": "DELE 1 / STAT / RSET / QUIT", "host": host, "port": port},
        _run,
        secret=password,
    )


# ---------------------------------------------------------------------------
# IMAP4rev1 (RFC 3501) Checks
# ---------------------------------------------------------------------------

def _imap_close(conn: imaplib.IMAP4) -> None:
    try:
        if getattr(conn, "state", None) != "LOGOUT":
            conn.logout()
    except Exception:
        pass
    try:
        conn.shutdown()
    except Exception:
        pass


def imap_health_checks(
    host: str, port: int, config: dict[str, Any], deadline: float
) -> list[dict[str, object]]:
    tls_enabled = bool(config["tls_enabled"])
    tls_port = int(config["tls_port"])
    checks: list[dict[str, object]] = []

    def _plain_probe() -> dict[str, object]:
        def _once() -> dict[str, object]:
            conn = imaplib.IMAP4(host, port, timeout=remaining(deadline))
            try:
                welcome = _decode(conn.welcome)
                if "OK" not in welcome:
                    raise ValueError(f"unexpected IMAP banner: {welcome!r}")
                typ, data = conn.capability()
                if typ != "OK":
                    raise ValueError(f"IMAP CAPABILITY returned {typ}")
                caps = sorted(set(conn.capabilities))
                has_starttls = "STARTTLS" in caps
                if has_starttls != tls_enabled:
                    raise ValueError(f"IMAP STARTTLS={has_starttls} != tls_enabled={tls_enabled}")
                conn.logout()
                return {
                    "banner": welcome[:256],
                    "capabilities": caps,
                    "starttls_advertised": has_starttls,
                    "raw_capability_lines": len(data or []),
                }
            finally:
                _imap_close(conn)

        return _with_single_conn_retry(config, deadline, _once)

    checks.append(
        run_check(
            "HEALTH/imap-banner-capability",
            {"protocol": "imap", "host": host, "port": port},
            _plain_probe,
        )
    )

    if tls_enabled:
        def _imaps_probe() -> dict[str, object]:
            def _once() -> dict[str, object]:
                conn = LabImap4Ssl(
                    host,
                    tls_port,
                    ssl_context=make_client_tls_context(),
                    timeout=remaining(deadline),
                )
                try:
                    sock = conn.socket()
                    if not isinstance(sock, ssl.SSLSocket):
                        raise ValueError("IMAPS socket is not SSLSocket")
                    tls_version = sock.version()
                    welcome = _decode(conn.welcome)
                    if "OK" not in welcome:
                        raise ValueError(f"unexpected IMAPS banner: {welcome!r}")
                    typ, _ = conn.capability()
                    if typ != "OK":
                        raise ValueError(f"IMAPS CAPABILITY returned {typ}")
                    caps = sorted(set(conn.capabilities))
                    if "IMAP4REV1" not in caps:
                        raise ValueError(f"IMAPS CAPABILITY missing IMAP4REV1: {caps!r}")
                    conn.logout()
                    return {
                        "tls_port": tls_port,
                        "tls_version": tls_version,
                        "verified_server_name": TLS_SERVER_NAME,
                        "banner": welcome[:256],
                        "capabilities": caps,
                    }
                finally:
                    _imap_close(conn)

            return _with_single_conn_retry(config, deadline, _once)

        checks.append(
            run_check(
                "HEALTH/imaps-tls-handshake",
                {"protocol": "imaps", "host": host, "tls_port": tls_port, "server_name": TLS_SERVER_NAME},
                _imaps_probe,
            )
        )

    return checks


def imap_check_banner_login(
    host: str, port: int, config: dict[str, Any], deadline: float
) -> dict[str, object]:
    username = str(config["username"])
    password = str(config["password"])
    tls_enabled = bool(config["tls_enabled"])

    def _run() -> dict[str, object]:
        def _once() -> dict[str, object]:
            conn = imaplib.IMAP4(host, port, timeout=remaining(deadline))
            try:
                welcome = _decode(conn.welcome)
                if "OK" not in welcome:
                    raise ValueError(f"expected * OK IMAP banner, got {welcome!r}")
                typ, _ = conn.capability()
                if typ != "OK":
                    raise ValueError(f"CAPABILITY returned {typ}")
                caps = sorted(set(conn.capabilities))
                if ("STARTTLS" in caps) != tls_enabled:
                    raise ValueError(
                        f"CAPABILITY STARTTLS={'STARTTLS' in caps} != tls_enabled={tls_enabled}"
                    )
                login_typ, _ = conn.login(username, password)
                if login_typ != "OK":
                    raise ValueError(f"LOGIN returned {login_typ}")
                noop_typ, _ = conn.noop()
                if noop_typ != "OK":
                    raise ValueError(f"NOOP returned {noop_typ}")
                logout_typ, _ = conn.logout()
                return {
                    "banner": welcome[:256],
                    "capabilities": caps,
                    "authenticated": True,
                    "noop_status": noop_typ,
                    "logout_status": logout_typ,
                }
            finally:
                _imap_close(conn)

        return _with_single_conn_retry(config, deadline, _once)

    return run_check(
        "BANNER_LOGIN/imap-capability-login-noop",
        {"command": "CAPABILITY/LOGIN/NOOP/LOGOUT", "host": host, "port": port, "username": username},
        _run,
        secret=password,
    )


def imap_check_list_fetch(
    host: str, port: int, config: dict[str, Any], deadline: float
) -> dict[str, object]:
    username = str(config["username"])
    password = str(config["password"])

    def _run() -> dict[str, object]:
        def _once() -> dict[str, object]:
            conn = imaplib.IMAP4(host, port, timeout=remaining(deadline))
            try:
                conn.login(username, password)
                list_typ, boxes = conn.list()
                if list_typ != "OK" or not boxes:
                    raise ValueError(f"LIST failed: {list_typ}")
                decoded_boxes = [_decode(b) for b in boxes if b is not None]
                if not any("INBOX" in b for b in decoded_boxes):
                    raise ValueError(f"LIST missing INBOX: {decoded_boxes}")
                if not any("Archive" in b for b in decoded_boxes):
                    raise ValueError(f"LIST missing Archive mailbox: {decoded_boxes}")

                sel_typ, _ = conn.select("INBOX", readonly=True)
                if sel_typ != "OK":
                    raise ValueError(f"EXAMINE INBOX returned {sel_typ}")
                srch_typ, srch_data = conn.search(None, "ALL")
                if srch_typ != "OK":
                    raise ValueError(f"SEARCH ALL returned {srch_typ}")
                msg_ids = _decode(srch_data[0]).split() if srch_data and srch_data[0] else []
                if len(msg_ids) != 2:
                    raise ValueError(f"expected 2 seeded INBOX messages, got {msg_ids}")

                fetch_typ, fetch_data = conn.fetch(
                    "1", "(RFC822.SIZE BODY.PEEK[HEADER] BODY.PEEK[TEXT])"
                )
                if fetch_typ != "OK":
                    raise ValueError(f"FETCH 1 returned {fetch_typ}")
                flattened = "\n".join(
                    _decode(part)
                    for item in fetch_data
                    for part in (item if isinstance(item, tuple) else (item,))
                    if part is not None
                )
                if "Protocol Target Lab Welcome (Message 1)" not in flattened:
                    raise ValueError("FETCH 1 header missing expected seeded Subject")
                if "fixture message 1" not in flattened:
                    raise ValueError("FETCH 1 body missing expected seeded text")

                # Also verify Archive mailbox is readable and holds its synthetic message.
                arch_typ, _ = conn.select("Archive", readonly=True)
                if arch_typ != "OK":
                    raise ValueError(f"EXAMINE Archive returned {arch_typ}")
                arch_srch_typ, arch_srch_data = conn.search(None, "ALL")
                if arch_srch_typ != "OK":
                    raise ValueError(f"Archive SEARCH ALL returned {arch_srch_typ}")
                arch_ids = (
                    _decode(arch_srch_data[0]).split()
                    if arch_srch_data and arch_srch_data[0]
                    else []
                )
                if len(arch_ids) != 1:
                    raise ValueError(f"expected 1 seeded Archive message, got {arch_ids}")

                conn.logout()
                return {
                    "mailboxes": decoded_boxes,
                    "inbox_count": len(msg_ids),
                    "archive_count": len(arch_ids),
                    "fetch_verified": True,
                }
            finally:
                _imap_close(conn)

        return _with_single_conn_retry(config, deadline, _once)

    return run_check(
        "LIST_FETCH/imap-list-examine-search-fetch",
        {"command": "LIST/EXAMINE/SEARCH/FETCH", "host": host, "port": port, "username": username},
        _run,
        secret=password,
    )


def imap_check_auth_reject(
    host: str, port: int, config: dict[str, Any], deadline: float
) -> list[dict[str, object]]:
    username = str(config["username"])
    password = str(config["password"])
    allow_write = bool(config["allow_mailbox_write"])
    checks: list[dict[str, object]] = []

    def _bad_auth() -> dict[str, object]:
        def _once() -> dict[str, object]:
            conn = imaplib.IMAP4(host, port, timeout=remaining(deadline))
            try:
                try:
                    typ, data = conn.login(username, _wrong_password(password))
                except imaplib.IMAP4.error as exc:
                    if _is_transient_single_conn_error(exc):
                        raise
                    return {"rejected": True, "reply": str(exc)[:128]}
                if typ != "NO":
                    raise ValueError(f"expected NO on invalid password, got {typ}: {data}")
                return {"rejected": True, "reply": _decode(data[0])[:128] if data else "NO"}
            finally:
                _imap_close(conn)

        return _with_single_conn_retry(config, deadline, _once)

    checks.append(
        run_check(
            "AUTH_REJECT/imap-invalid-password",
            {"command": "LOGIN(invalid)", "username": username, "expect": "NO"},
            _bad_auth,
            secret=password,
        )
    )

    if not allow_write:
        def _readonly_append() -> dict[str, object]:
            def _once() -> dict[str, object]:
                conn = imaplib.IMAP4(host, port, timeout=remaining(deadline))
                try:
                    conn.login(username, password)
                    sample = (
                        "From: probe@protocol-target-lab.test\r\n"
                        f"To: {username}@protocol-target-lab.test\r\n"
                        "Subject: Blocked Append Probe\r\n"
                        "\r\n"
                        "Must be rejected when allow_mailbox_write=false.\r\n"
                    ).encode("utf-8")
                    rejected = False
                    reply = ""
                    try:
                        typ, data = conn.append("INBOX", "", None, sample)
                        reply = f"{typ}: {_decode(data[0]) if data else ''}"
                        if typ == "NO":
                            rejected = True
                    except imaplib.IMAP4.error as exc:
                        rejected = True
                        reply = str(exc)
                    if not rejected:
                        raise ValueError(
                            f"allow_mailbox_write=false expected APPEND rejection, got {reply!r}"
                        )
                    conn.select("INBOX", readonly=True)
                    _, srch_data = conn.search(None, "ALL")
                    ids = _decode(srch_data[0]).split() if srch_data and srch_data[0] else []
                    if len(ids) != 2:
                        raise ValueError(
                            f"read-only INBOX count changed: expected 2, got {len(ids)}"
                        )
                    conn.logout()
                    return {
                        "write_blocked": True,
                        "reply": reply[:128],
                        "remaining_messages": len(ids),
                    }
                finally:
                    _imap_close(conn)

            return _with_single_conn_retry(config, deadline, _once)

        checks.append(
            run_check(
                "AUTH_REJECT/imap-readonly-append-blocked",
                {"command": "APPEND INBOX (allow_mailbox_write=false)", "expect": "NO"},
                _readonly_append,
                secret=password,
            )
        )

    return checks


def imap_check_tls(
    host: str, port: int, config: dict[str, Any], deadline: float
) -> list[dict[str, object]]:
    username = str(config["username"])
    password = str(config["password"])
    tls_port = int(config["tls_port"])
    checks: list[dict[str, object]] = []

    def _starttls() -> dict[str, object]:
        def _once() -> dict[str, object]:
            conn = imaplib.IMAP4(host, port, timeout=remaining(deadline))
            try:
                conn.capability()
                if "STARTTLS" not in conn.capabilities:
                    raise ValueError("IMAP CAPABILITY did not advertise STARTTLS")
                conn.host = TLS_SERVER_NAME
                typ, _ = conn.starttls(ssl_context=make_client_tls_context())
                if typ != "OK":
                    raise ValueError(f"STARTTLS returned {typ}")
                sock = conn.socket()
                if not isinstance(sock, ssl.SSLSocket):
                    raise ValueError("IMAP socket was not upgraded to SSLSocket")
                tls_version = sock.version()
                cipher = sock.cipher()
                conn.capability()
                if "STARTTLS" in conn.capabilities:
                    raise ValueError("STARTTLS must not be advertised after TLS upgrade")
                login_typ, _ = conn.login(username, password)
                if login_typ != "OK":
                    raise ValueError(f"post-STARTTLS LOGIN returned {login_typ}")
                conn.select("INBOX", readonly=True)
                _, srch_data = conn.search(None, "ALL")
                ids = _decode(srch_data[0]).split() if srch_data and srch_data[0] else []
                if len(ids) != 2:
                    raise ValueError(f"expected 2 INBOX messages over STARTTLS, got {len(ids)}")
                conn.logout()
                return {
                    "mode": "STARTTLS",
                    "port": port,
                    "tls_version": tls_version,
                    "cipher": cipher[0] if cipher else None,
                    "verified_server_name": TLS_SERVER_NAME,
                    "inbox_count": len(ids),
                }
            finally:
                _imap_close(conn)

        return _with_single_conn_retry(config, deadline, _once)

    def _imaps() -> dict[str, object]:
        def _once() -> dict[str, object]:
            conn = LabImap4Ssl(
                host,
                tls_port,
                ssl_context=make_client_tls_context(),
                timeout=remaining(deadline),
            )
            try:
                sock = conn.socket()
                if not isinstance(sock, ssl.SSLSocket):
                    raise ValueError("IMAPS socket is not SSLSocket")
                tls_version = sock.version()
                cipher = sock.cipher()
                login_typ, _ = conn.login(username, password)
                if login_typ != "OK":
                    raise ValueError(f"IMAPS LOGIN returned {login_typ}")
                conn.select("INBOX", readonly=True)
                _, srch_data = conn.search(None, "ALL")
                ids = _decode(srch_data[0]).split() if srch_data and srch_data[0] else []
                if len(ids) != 2:
                    raise ValueError(f"expected 2 INBOX messages over IMAPS, got {len(ids)}")
                conn.logout()
                return {
                    "mode": "IMAPS",
                    "tls_port": tls_port,
                    "tls_version": tls_version,
                    "cipher": cipher[0] if cipher else None,
                    "verified_server_name": TLS_SERVER_NAME,
                    "inbox_count": len(ids),
                }
            finally:
                _imap_close(conn)

        return _with_single_conn_retry(config, deadline, _once)

    checks.append(
        run_check(
            "TLS/imap-explicit-starttls",
            {"mode": "STARTTLS", "host": host, "port": port, "server_name": TLS_SERVER_NAME},
            _starttls,
            secret=password,
        )
    )
    checks.append(
        run_check(
            "TLS/imaps-implicit-tls",
            {"mode": "IMAPS", "host": host, "tls_port": tls_port, "server_name": TLS_SERVER_NAME},
            _imaps,
            secret=password,
        )
    )
    return checks


def imap_check_write_roundtrip(
    host: str, port: int, config: dict[str, Any], deadline: float
) -> dict[str, object]:
    username = str(config["username"])
    password = str(config["password"])
    marker = f"plab-imap-roundtrip-{int(time.time() * 1000)}"
    payload = (
        "From: verifier@protocol-target-lab.test\r\n"
        f"To: {username}@protocol-target-lab.test\r\n"
        f"Subject: {marker}\r\n"
        "Date: Thu, 04 Jan 2024 00:00:00 +0000\r\n"
        f"Message-ID: <{marker}@protocol-target-lab.test>\r\n"
        "\r\n"
        "Ephemeral IMAP APPEND/SEARCH/FETCH/EXPUNGE verification message.\r\n"
    ).encode("utf-8")

    def _run() -> dict[str, object]:
        def _once() -> dict[str, object]:
            conn = imaplib.IMAP4(host, port, timeout=remaining(deadline))
            appended = False
            expunged = False
            try:
                conn.login(username, password)
                app_typ, _ = conn.append("INBOX", "", None, payload)
                if app_typ != "OK":
                    raise ValueError(f"APPEND INBOX returned {app_typ}")
                appended = True

                sel_typ, _ = conn.select("INBOX", readonly=False)
                if sel_typ != "OK":
                    raise ValueError(f"SELECT INBOX returned {sel_typ}")
                srch_typ, srch_data = conn.search(None, "SUBJECT", f'"{marker}"')
                if srch_typ != "OK":
                    raise ValueError(f"SEARCH SUBJECT returned {srch_typ}")
                matched = _decode(srch_data[0]).split() if srch_data and srch_data[0] else []
                if len(matched) != 1:
                    raise ValueError(f"expected 1 appended message matching marker, got {matched}")

                msg_seq = matched[0]
                fetch_typ, fetch_data = conn.fetch(msg_seq, "(BODY.PEEK[TEXT])")
                if fetch_typ != "OK":
                    raise ValueError(f"FETCH appended message returned {fetch_typ}")
                fetched_text = "\n".join(
                    _decode(part)
                    for item in fetch_data
                    for part in (item if isinstance(item, tuple) else (item,))
                    if part is not None
                )
                if "APPEND/SEARCH/FETCH/EXPUNGE" not in fetched_text:
                    raise ValueError("FETCH of appended message did not match payload")

                store_typ, _ = conn.store(msg_seq, "+FLAGS", r"(\Deleted)")
                if store_typ != "OK":
                    raise ValueError(f"STORE +FLAGS (\\Deleted) returned {store_typ}")
                exp_typ, _ = conn.expunge()
                if exp_typ != "OK":
                    raise ValueError(f"EXPUNGE returned {exp_typ}")
                expunged = True

                _, after_data = conn.search(None, "ALL")
                after_ids = _decode(after_data[0]).split() if after_data and after_data[0] else []
                if len(after_ids) != 2:
                    raise ValueError(
                        f"expected INBOX restored to 2 seeded messages after EXPUNGE, got {len(after_ids)}"
                    )
                conn.logout()
                return {
                    "appended": True,
                    "fetched_marker": marker,
                    "expunged": True,
                    "restored_count": len(after_ids),
                }
            finally:
                if appended and not expunged:
                    try:
                        conn.select("INBOX", readonly=False)
                        typ, cleanup_data = conn.search(None, "SUBJECT", f'"{marker}"')
                        if typ == "OK" and cleanup_data and cleanup_data[0]:
                            for seq in _decode(cleanup_data[0]).split():
                                conn.store(seq, "+FLAGS", r"(\Deleted)")
                            conn.expunge()
                    except Exception:
                        pass
                _imap_close(conn)

        return _with_single_conn_retry(config, deadline, _once)

    return run_check(
        "WRITE_ROUNDTRIP/imap-append-search-fetch-expunge",
        {"command": "APPEND/SEARCH/FETCH/STORE/EXPUNGE", "host": host, "port": port},
        _run,
        secret=password,
    )


def main(argv: list[str] | None = None) -> int:
    started = time.monotonic()
    deadline = started + DEADLINE_SECONDS
    report: dict[str, object] = {"passed": False, "checks": []}
    secret = ""

    def _timeout(_signum: int, _frame: object) -> None:
        raise TimeoutError("overall mail verification deadline exceeded (30 seconds)")

    signal.signal(signal.SIGALRM, _timeout)
    signal.alarm(int(DEADLINE_SECONDS))
    try:
        parser = Parser(description=__doc__)
        parser.add_argument("--profile", choices=("pop3", "imap"), required=True)
        parser.add_argument("--host", required=True)
        parser.add_argument("--port", type=int, required=True)
        parser.add_argument("--method", default="ALL")
        parser.add_argument("--path", required=True)
        parser.add_argument("--config-json", required=True)
        parser.add_argument("--health", action="store_true")
        args = parser.parse_args(argv)

        profile = args.profile
        raw_cfg = json.loads(args.config_json)
        if isinstance(raw_cfg, dict) and isinstance(raw_cfg.get("password"), str):
            secret = raw_cfg["password"]
        config = validate_config(raw_cfg, profile)
        if not (1 <= args.port <= 65535):
            raise ValueError("port must be between 1 and 65535")
        if args.path != profile:
            raise ValueError(f"path must be {profile!r}")

        tls_enabled = bool(config["tls_enabled"])
        allow_write = bool(config["allow_mailbox_write"])
        checks: list[dict[str, object]] = []

        if args.health:
            if profile == "pop3":
                checks.extend(pop3_health_checks(args.host, args.port, config, deadline))
            else:
                checks.extend(imap_health_checks(args.host, args.port, config, deadline))
        else:
            valid_methods = POP3_METHODS if profile == "pop3" else IMAP_METHODS
            if args.method not in valid_methods:
                raise ValueError(f"unsupported method {args.method!r} for profile {profile!r}")
            if args.method == "TLS" and not tls_enabled:
                raise ValueError("TLS case requires tls_enabled=true")
            if args.method == "WRITE_ROUNDTRIP" and not allow_write:
                raise ValueError("WRITE_ROUNDTRIP case requires allow_mailbox_write=true")

            if profile == "pop3":
                if args.method in ("BANNER_LOGIN", "ALL"):
                    checks.append(pop3_check_banner_login(args.host, args.port, config, deadline))
                if args.method in ("LIST_RETR", "ALL"):
                    checks.append(pop3_check_list_retr(args.host, args.port, config, deadline))
                if args.method in ("AUTH_REJECT", "ALL"):
                    checks.extend(pop3_check_auth_reject(args.host, args.port, config, deadline))
                if args.method == "TLS" or (args.method == "ALL" and tls_enabled):
                    checks.extend(pop3_check_tls(args.host, args.port, config, deadline))
                if args.method == "WRITE_ROUNDTRIP":
                    checks.append(pop3_check_write_roundtrip(args.host, args.port, config, deadline))
            else:
                if args.method in ("BANNER_LOGIN", "ALL"):
                    checks.append(imap_check_banner_login(args.host, args.port, config, deadline))
                if args.method in ("LIST_FETCH", "ALL"):
                    checks.append(imap_check_list_fetch(args.host, args.port, config, deadline))
                if args.method in ("AUTH_REJECT", "ALL"):
                    checks.extend(imap_check_auth_reject(args.host, args.port, config, deadline))
                if args.method == "TLS" or (args.method == "ALL" and tls_enabled):
                    checks.extend(imap_check_tls(args.host, args.port, config, deadline))
                if args.method == "WRITE_ROUNDTRIP":
                    checks.append(imap_check_write_roundtrip(args.host, args.port, config, deadline))

        report["checks"] = checks
    except Exception as exc:  # noqa: BLE001
        report["error"] = scrub_text(str(exc), secret)[:512]
    finally:
        signal.alarm(0)

    checks_list: list[Any] = report["checks"]  # type: ignore[assignment]
    passed_count = sum(1 for c in checks_list if c.get("passed"))
    report["summary"] = {
        "total": len(checks_list),
        "passed": passed_count,
        "failed": len(checks_list) - passed_count,
    }
    report["passed"] = (
        bool(checks_list) and passed_count == len(checks_list) and "error" not in report
    )
    report["seconds"] = round(time.monotonic() - started, 6)
    raw = json.dumps(report, separators=(",", ":"), allow_nan=False)
    if len(raw.encode("utf-8")) > 524288:
        report = {
            "passed": False,
            "checks": [],
            "summary": report["summary"],
            "seconds": report["seconds"],
            "error": "client report exceeds 512 KiB",
        }
        raw = json.dumps(report, separators=(",", ":"))
    print(raw, flush=True)
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
