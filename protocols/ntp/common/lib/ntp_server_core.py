"""Supervised chronyd runner shared by NTP and SNTP server roles."""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
from typing import Any

from ntp_config import CHRONY_LOCAL_REF_ID, render_chrony_conf, validate_server_config

CHRONY_VERSION = "4.9"
DEFAULT_CHRONYD = "/usr/local/sbin/chronyd"
MAX_LOG_LINE_LEN = 512


def emit(event: str, **fields: Any) -> None:
    payload: dict[str, Any] = {"event": event, **fields}
    sys.stdout.write(json.dumps(payload, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def build_chronyd_argv(chronyd_path: str, conf_path: str) -> list[str]:
    """Build foreground, no-clock-adjustment chronyd command line."""
    # -4: IPv4 UDP only
    # -d: foreground mode, log to stdout/stderr (no daemonize / no syslog)
    # -x: disable host kernel clock control (never requires CAP_SYS_TIME)
    # -U: allow non-root execution (e.g. UID 65532 on unprivileged ports >= 1024)
    return [chronyd_path, "-4", "-d", "-x", "-U", "-f", conf_path]


def run_daemon(profile: str, raw_config: dict[str, Any], chronyd_path: str = DEFAULT_CHRONYD) -> int:
    """Validate config, write chrony.conf, supervise chronyd, and exit cleanly on SIGTERM."""
    cfg = validate_server_config(raw_config)
    stop_requested = False
    proc: subprocess.Popen[str] | None = None

    def _handle_signal(signum: int, _frame: Any) -> None:
        nonlocal stop_requested
        stop_requested = True
        if proc is not None and proc.poll() is None:
            try:
                proc.terminate()
            except ProcessLookupError:
                pass

    prev_term = signal.signal(signal.SIGTERM, _handle_signal)
    prev_int = signal.signal(signal.SIGINT, _handle_signal)

    try:
        with tempfile.TemporaryDirectory(prefix="plab-chrony-") as workdir:
            os.chmod(workdir, 0o700)
            conf_path = str(Path(workdir) / "chrony.conf")
            pidfile_path = str(Path(workdir) / "chronyd.pid")
            conf_text = render_chrony_conf(cfg, profile=profile, pidfile=pidfile_path)
            Path(conf_path).write_text(conf_text, encoding="utf-8")

            argv = build_chronyd_argv(chronyd_path, conf_path)
            emit(
                "chrony_starting",
                profile=profile,
                chrony_version=CHRONY_VERSION,
                bind_ip=cfg["bind_ip"],
                port=cfg["port"],
                stratum=cfg["stratum"],
                allow_cidr=cfg["allow_cidr"],
                ratelimit_enabled=cfg["ratelimit_enabled"],
                ref_id=CHRONY_LOCAL_REF_ID,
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

            if stop_requested and proc.poll() is None:
                try:
                    proc.terminate()
                except ProcessLookupError:
                    pass

            assert proc.stdout is not None
            try:
                for raw_line in proc.stdout:
                    line = raw_line.rstrip("\r\n")
                    if line:
                        emit("chronyd_log", profile=profile, message=line[:MAX_LOG_LINE_LEN])
            finally:
                proc.stdout.close()

            try:
                rc = proc.wait(timeout=5.0)
            except subprocess.TimeoutExpired:
                proc.kill()
                rc = proc.wait(timeout=5.0)

            if stop_requested:
                emit("chrony_stopped", profile=profile, reason="signal", returncode=rc)
                return 0

            emit("chrony_exited", profile=profile, returncode=rc)
            return rc if rc > 0 else 1
    finally:
        signal.signal(signal.SIGTERM, prev_term)
        signal.signal(signal.SIGINT, prev_int)


def run_cli(profile: str, argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=f"Supervised chronyd server ({profile.upper()} profile)")
    parser.add_argument("--config-json", required=True, help="JSON server configuration")
    parser.add_argument("--chronyd", default=DEFAULT_CHRONYD, help="Path to chronyd executable")
    args = parser.parse_args(argv)
    try:
        raw_config = json.loads(args.config_json)
    except json.JSONDecodeError as exc:
        emit("config_error", profile=profile, message=f"invalid config JSON: {exc}")
        return 2
    try:
        return run_daemon(profile, raw_config, chronyd_path=args.chronyd)
    except Exception as exc:  # noqa: BLE001
        emit("server_error", profile=profile, message=str(exc))
        return 2
