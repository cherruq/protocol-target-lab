"""Active finite-request NTP/SNTP client core powered by ntplib 0.4.0."""
from __future__ import annotations

import json
import socket
import sys
import time
from typing import Any

import ntplib

from ntp_config import validate_client_form
from ntp_verify import query_ntp_once


def _error_attempt(kind: str, message: str, elapsed_ms: int) -> dict[str, Any]:
    return {
        "responded": False,
        "version": None,
        "mode": None,
        "stratum": None,
        "leap": None,
        "ref_id": None,
        "offset_ms": None,
        "delay_ms": None,
        "root_delay_ms": None,
        "root_dispersion_ms": None,
        "tx_timestamp": None,
        "elapsed_ms": elapsed_ms,
        "error": {"kind": kind, "message": message},
    }


def execute_once(form: dict[str, Any], profile: str) -> dict[str, Any]:
    """Execute one bounded NTP/SNTP query using a single combined timeout budget."""
    host = str(form["host"])
    port = int(form["port"])
    version = int(form["version"])
    timeout_s = max(0.2, int(form["timeout_ms"]) / 1000.0)
    started = time.monotonic()

    try:
        reply = query_ntp_once(host, port, version=version, timeout_s=timeout_s)
    except TimeoutError:
        elapsed_ms = int(round((time.monotonic() - started) * 1000))
        return _error_attempt("timeout", f"等待 {host}:{port} 响应超时（{form['timeout_ms']} ms）。", elapsed_ms)
    except socket.gaierror as exc:
        elapsed_ms = int(round((time.monotonic() - started) * 1000))
        return _error_attempt("dns", f"目标主机 {host} 解析失败：{exc}", elapsed_ms)
    except ntplib.NTPException as exc:
        elapsed_ms = int(round((time.monotonic() - started) * 1000))
        return _error_attempt("protocol", f"NTP 报文解析失败：{exc}", elapsed_ms)
    except OSError as exc:
        elapsed_ms = int(round((time.monotonic() - started) * 1000))
        return _error_attempt("network", f"UDP 通信失败：{exc}", elapsed_ms)

    elapsed_ms = reply["elapsed_ms"]

    # Validate RFC 4330 / RFC 5905 unicast server reply invariants.
    if profile == "sntp":
        if reply["mode"] != 4:
            return _error_attempt(
                "protocol",
                f"RFC 4330 校验失败：期望单播服务端模式 4，实际收到模式 {reply['mode']}。",
                elapsed_ms,
            )
        if not reply["orig_matches"]:
            return _error_attempt(
                "protocol",
                "RFC 4330 校验失败：响应中的 Originate Timestamp 与请求发送时间戳不一致。",
                elapsed_ms,
            )
        if not (1 <= reply["stratum"] <= 15):
            return _error_attempt(
                "protocol",
                f"RFC 4330 校验失败：Stratum {reply['stratum']} 不在有效同步范围 1..15（0 为 KoD，16 为未同步）。",
                elapsed_ms,
            )
        if reply["tx_timestamp_raw"] <= 0:
            return _error_attempt(
                "protocol",
                "RFC 4330 校验失败：Transmit Timestamp 为 0。",
                elapsed_ms,
            )
    else:
        if reply["mode"] not in (4, 2):
            return _error_attempt(
                "protocol",
                f"NTP 响应模式无效：期望服务端模式 4（或对称被动 2），实际收到模式 {reply['mode']}。",
                elapsed_ms,
            )
        if not reply["orig_matches"]:
            return _error_attempt(
                "protocol",
                "NTP 校验失败：响应中的 Originate Timestamp 与请求发送时间戳不一致。",
                elapsed_ms,
            )
        if reply["tx_timestamp_raw"] <= 0:
            return _error_attempt(
                "protocol",
                "NTP 校验失败：Transmit Timestamp 为 0。",
                elapsed_ms,
            )

    return {
        "responded": True,
        "version": reply["version"],
        "mode": reply["mode"],
        "stratum": reply["stratum"],
        "leap": reply["leap"],
        "ref_id": reply["ref_id"],
        "offset_ms": reply["offset_ms"],
        "delay_ms": reply["delay_ms"],
        "root_delay_ms": reply["root_delay_ms"],
        "root_dispersion_ms": reply["root_dispersion_ms"],
        "tx_timestamp": reply["tx_timestamp"],
        "elapsed_ms": elapsed_ms,
        "error": None,
    }


def run_worker(profile: str, allowed_versions: tuple[int, ...]) -> int:
    """Line-oriented stdin/stdout loop for disposable active client containers."""
    first_line = sys.stdin.readline()
    if not first_line:
        return 2
    try:
        form = validate_client_form(json.loads(first_line), allowed_versions)
    except Exception:  # noqa: BLE001
        return 2

    sys.stdout.write("ready\n")
    sys.stdout.flush()

    for line in sys.stdin:
        command = line.strip()
        if command == "quit":
            return 0
        if command != "send":
            return 2
        result = execute_once(form, profile=profile)
        sys.stdout.write(json.dumps(result, ensure_ascii=False) + "\n")
        sys.stdout.flush()
    return 0
