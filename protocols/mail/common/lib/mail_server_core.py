"""Supervised Dovecot 2.3.x foreground runner shared by POP3 and IMAP server roles."""
from __future__ import annotations

import argparse
import grp
import json
import pwd
import signal
import subprocess
import sys
import threading
from typing import Any

from mail_config import (
    DEFAULT_WORKDIR,
    DOVECOT_VERSION,
    prepare_runtime_dir,
    validate_config,
)

DEFAULT_DOVECOT = "/usr/local/sbin/dovecot"
MAX_LOG_LINE_LEN = 512
LOG_LOCK = threading.Lock()


def scrub_secret(text: str, secret: str) -> str:
    if secret and secret in text:
        return text.replace(secret, "[REDACTED]")
    return text


def emit(event: str, *, secret: str = "", **fields: Any) -> None:
    payload: dict[str, Any] = {"event": event}
    for key, value in fields.items():
        if isinstance(value, str):
            payload[key] = scrub_secret(value, secret)
        else:
            payload[key] = value
    line = json.dumps(payload, ensure_ascii=False) + "\n"
    with LOG_LOCK:
        sys.stdout.write(line)
        sys.stdout.flush()


def build_dovecot_argv(dovecot_path: str, conf_path: str) -> list[str]:
    return [dovecot_path, "-F", "-c", conf_path]


def _lookup_ugid(user: str, group: str) -> tuple[int | None, int | None]:
    try:
        return pwd.getpwnam(user).pw_uid, grp.getgrnam(group).gr_gid
    except KeyError:
        return None, None


def run_daemon(
    profile: str,
    raw_config: dict[str, Any],
    *,
    dovecot_path: str = DEFAULT_DOVECOT,
    workdir: str = DEFAULT_WORKDIR,
) -> int:
    cfg = validate_config(raw_config, profile)
    secret = cfg["password"]
    stop_requested = False
    proc: subprocess.Popen[str] | None = None

    def _handle_signal(_signum: int, _frame: Any) -> None:
        nonlocal stop_requested
        stop_requested = True
        # Check `returncode is None` instead of calling `proc.poll()` so the signal handler
        # stays lock-free and never contends on `Popen._waitpid_lock`.
        if proc is not None and proc.returncode is None:
            try:
                proc.terminate()
            except ProcessLookupError:
                pass

    prev_term = signal.signal(signal.SIGTERM, _handle_signal)
    prev_int = signal.signal(signal.SIGINT, _handle_signal)

    try:
        vmail_uid, vmail_gid = _lookup_ugid("vmail", "vmail")
        dovecot_uid, dovecot_gid = _lookup_ugid("dovecot", "dovecot")
        conf_path = prepare_runtime_dir(
            cfg,
            profile,
            workdir=workdir,
            vmail_uid=vmail_uid,
            vmail_gid=vmail_gid,
            dovecot_uid=dovecot_uid,
            dovecot_gid=dovecot_gid,
        )
        if stop_requested:
            emit("dovecot_stopped", secret=secret, profile=profile, reason="signal", returncode=0)
            return 0

        argv = build_dovecot_argv(dovecot_path, str(conf_path))
        emit(
            "dovecot_starting",
            secret=secret,
            profile=profile,
            dovecot_version=DOVECOT_VERSION,
            bind_ip=cfg["bind_ip"],
            port=cfg["port"],
            tls_enabled=cfg["tls_enabled"],
            tls_port=cfg["tls_port"] if cfg["tls_enabled"] else None,
            username=cfg["username"],
            allow_mailbox_write=cfg["allow_mailbox_write"],
            max_connections=cfg["max_connections"],
        )

        proc = subprocess.Popen(
            argv,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            encoding="utf-8",
            errors="replace",
            bufsize=1,
        )

        if stop_requested and proc.returncode is None:
            try:
                proc.terminate()
            except ProcessLookupError:
                pass

        assert proc.stdout is not None
        try:
            for raw_line in proc.stdout:
                line = raw_line.rstrip("\r\n")
                if line:
                    emit(
                        "dovecot_log",
                        secret=secret,
                        profile=profile,
                        message=line[:MAX_LOG_LINE_LEN],
                    )
        finally:
            proc.stdout.close()

        try:
            rc = proc.wait(timeout=8.0)
        except subprocess.TimeoutExpired:
            proc.kill()
            rc = proc.wait(timeout=5.0)

        if stop_requested:
            emit("dovecot_stopped", secret=secret, profile=profile, reason="signal", returncode=rc)
            return 0

        emit("dovecot_exited", secret=secret, profile=profile, returncode=rc)
        return rc if rc > 0 else 1
    finally:
        signal.signal(signal.SIGTERM, prev_term)
        signal.signal(signal.SIGINT, prev_int)


def run_cli(profile: str, argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=f"Supervised Dovecot server ({profile.upper()})")
    parser.add_argument("--config-json", required=True, help="JSON server configuration")
    parser.add_argument("--dovecot", default=DEFAULT_DOVECOT, help="Path to dovecot executable")
    parser.add_argument("--workdir", default=DEFAULT_WORKDIR, help="Ephemeral Dovecot runtime directory")
    args = parser.parse_args(argv)
    try:
        raw_config = json.loads(args.config_json)
    except json.JSONDecodeError as exc:
        emit("config_error", profile=profile, message=f"invalid config JSON: {exc}")
        return 2
    secret = raw_config.get("password", "") if isinstance(raw_config, dict) else ""
    if not isinstance(secret, str):
        secret = ""
    try:
        return run_daemon(profile, raw_config, dovecot_path=args.dovecot, workdir=args.workdir)
    except Exception as exc:  # noqa: BLE001
        emit("server_error", secret=secret, profile=profile, message=str(exc))
        return 2
