"""Independent ntplib-based verification client for NTP and SNTP servers."""
from __future__ import annotations

import argparse
from datetime import datetime, timezone
import json
import math
import socket
import struct
import sys
import time
from typing import Any

import ntplib

from ntp_config import format_ref_id, validate_server_config

NTP_EPOCH_DELTA = ntplib.NTP.NTP_DELTA
NTP_HEADER_LEN = 48


def _ntp_ts_to_iso(ntp_ts: float) -> str:
    unix_ts = ntplib.ntp_to_system_time(ntp_ts)
    return datetime.fromtimestamp(unix_ts, tz=timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%fZ")


def _encode_ntp_ts(ntp_ts: float) -> tuple[int, int]:
    integ = int(ntp_ts)
    frac = int(abs(ntp_ts - integ) * (1 << 32))
    return integ, frac


def query_ntp_once(host: str, port: int, version: int, timeout_s: float) -> dict[str, Any]:
    """Send a single unicast NTP/SNTP client query (mode=3) with a single combined deadline."""
    started = time.monotonic()
    deadline = started + timeout_s

    addrinfos = socket.getaddrinfo(host, port, type=socket.SOCK_DGRAM)
    if not addrinfos:
        raise OSError(f"cannot resolve {host}:{port}")
    # Prefer IPv4 when available, otherwise use the first returned address family.
    chosen = next((ai for ai in addrinfos if ai[0] == socket.AF_INET), addrinfos[0])
    family, sockaddr = chosen[0], chosen[4]

    remaining = deadline - time.monotonic()
    if remaining <= 0:
        raise TimeoutError(f"timed out resolving {host}:{port}")

    sent_sys = time.time()
    sent_ntp = ntplib.system_to_ntp_time(sent_sys)
    sent_integ, sent_frac = _encode_ntp_ts(sent_ntp)
    sent_exact = sent_integ + sent_frac / float(1 << 32)

    query = ntplib.NTPPacket(version=version, mode=3, tx_timestamp=sent_exact)
    wire = query.to_data()

    with socket.socket(family, socket.SOCK_DGRAM) as sock:
        sock.settimeout(remaining)
        sock.sendto(wire, sockaddr)
        while True:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError(f"no NTP reply from {host}:{port} within {timeout_s:.2f}s")
            sock.settimeout(remaining)
            try:
                data, src_addr = sock.recvfrom(512)
            except socket.timeout as exc:
                raise TimeoutError(f"no NTP reply from {host}:{port} within {timeout_s:.2f}s") from exc
            if src_addr[0] == sockaddr[0] and src_addr[1] == sockaddr[1]:
                break

    dest_ntp = ntplib.system_to_ntp_time(time.time())
    elapsed_ms = int(round((time.monotonic() - started) * 1000))

    if len(data) < NTP_HEADER_LEN:
        raise ntplib.NTPException(f"truncated NTP response ({len(data)} bytes < {NTP_HEADER_LEN})")

    stats = ntplib.NTPStats()
    stats.from_data(data)
    stats.dest_timestamp = dest_ntp

    # Extract raw 64-bit originate timestamp directly from wire bytes 24..32 for exact echo verification.
    orig_integ, orig_frac = struct.unpack("!2I", data[24:32])
    orig_matches = (orig_integ == sent_integ and orig_frac == sent_frac)

    offset_ms = round(stats.offset * 1000.0, 3)
    delay_ms = round(stats.delay * 1000.0, 3)
    root_delay_ms = round(stats.root_delay * 1000.0, 3)
    root_dispersion_ms = round(stats.root_dispersion * 1000.0, 3)

    if not all(math.isfinite(x) for x in (offset_ms, delay_ms, root_delay_ms, root_dispersion_ms)):
        raise ntplib.NTPException("non-finite NTP timing metrics")

    return {
        "version": int(stats.version),
        "mode": int(stats.mode),
        "mode_name": ntplib.mode_to_text(stats.mode) if stats.mode in ntplib.NTP.MODE_TABLE else "unknown",
        "stratum": int(stats.stratum),
        "leap": int(stats.leap),
        "leap_name": ntplib.leap_to_text(stats.leap) if stats.leap in ntplib.NTP.LEAP_TABLE else "unknown",
        "poll": int(stats.poll),
        "precision": int(stats.precision),
        "ref_id": format_ref_id(int(stats.ref_id), int(stats.stratum)),
        "ref_id_hex": f"0x{int(stats.ref_id):08x}",
        "orig_timestamp": stats.orig_timestamp,
        "sent_tx_timestamp": sent_exact,
        "orig_matches": orig_matches,
        "recv_timestamp": stats.recv_timestamp,
        "tx_timestamp_raw": stats.tx_timestamp,
        "tx_timestamp": _ntp_ts_to_iso(stats.tx_timestamp) if stats.tx_timestamp > 0 else "",
        "ref_timestamp_raw": stats.ref_timestamp,
        "offset_ms": offset_ms,
        "delay_ms": delay_ms,
        "root_delay_ms": root_delay_ms,
        "root_dispersion_ms": root_dispersion_ms,
        "packet_bytes": len(data),
        "elapsed_ms": elapsed_ms,
    }


def _validate_reply(reply: dict[str, Any], expected_version: int, expected_stratum: int, profile: str) -> list[str]:
    errors: list[str] = []
    if reply["mode"] != 4:
        errors.append(f"expected server mode 4, got {reply['mode']}")
    if reply["version"] != expected_version:
        errors.append(f"expected version {expected_version}, got {reply['version']}")
    if reply["stratum"] != expected_stratum:
        errors.append(f"expected stratum {expected_stratum}, got {reply['stratum']}")
    if reply["leap"] == 3:
        errors.append("leap indicator is 3 (unsynchronized)")
    if not reply["orig_matches"]:
        errors.append("originate timestamp does not match client transmit timestamp")
    if reply["tx_timestamp_raw"] <= 0:
        errors.append("transmit timestamp is zero")
    if profile == "sntp" and not (1 <= reply["stratum"] <= 15):
        errors.append(f"RFC 4330 invalid unicast stratum {reply['stratum']}")
    if reply["recv_timestamp"] <= 0:
        errors.append("receive timestamp is zero")
    return errors


def check_health(host: str, port: int, profile: str, config: dict[str, Any]) -> dict[str, Any]:
    started = time.monotonic()
    try:
        reply = query_ntp_once(host, port, version=4, timeout_s=2.0)
        errors = _validate_reply(reply, expected_version=4, expected_stratum=config["stratum"], profile=profile)
        return {
            "passed": not errors,
            "seconds": round(time.monotonic() - started, 4),
            "profile": profile,
            "stratum": reply["stratum"],
            "mode": reply["mode"],
            "leap": reply["leap"],
            "ref_id": reply["ref_id"],
            "error": "; ".join(errors) if errors else None,
        }
    except Exception as exc:  # noqa: BLE001
        return {
            "passed": False,
            "seconds": round(time.monotonic() - started, 4),
            "profile": profile,
            "error": str(exc),
        }


def check_time_query(host: str, port: int, profile: str, config: dict[str, Any]) -> dict[str, Any]:
    started = time.monotonic()
    req = {"profile": profile, "host": host, "port": port, "version": 4, "mode": 3}
    try:
        reply = query_ntp_once(host, port, version=4, timeout_s=3.0)
        errors = _validate_reply(reply, expected_version=4, expected_stratum=config["stratum"], profile=profile)
        return {
            "name": "TIME_QUERY",
            "passed": not errors,
            "seconds": round(time.monotonic() - started, 4),
            "error": "; ".join(errors) if errors else None,
            "request": req,
            "response": {
                "version": reply["version"],
                "mode": reply["mode"],
                "stratum": reply["stratum"],
                "leap": reply["leap"],
                "ref_id": reply["ref_id"],
                "ref_id_hex": reply["ref_id_hex"],
                "orig_matches": reply["orig_matches"],
                "tx_timestamp": reply["tx_timestamp"],
                "offset_ms": reply["offset_ms"],
                "delay_ms": reply["delay_ms"],
                "root_delay_ms": reply["root_delay_ms"],
                "root_dispersion_ms": reply["root_dispersion_ms"],
                "packet_bytes": reply["packet_bytes"],
            },
        }
    except Exception as exc:  # noqa: BLE001
        return {
            "name": "TIME_QUERY",
            "passed": False,
            "seconds": round(time.monotonic() - started, 4),
            "error": str(exc),
            "request": req,
        }


def check_version_compat(host: str, port: int, profile: str, config: dict[str, Any]) -> dict[str, Any]:
    started = time.monotonic()
    versions = (3, 4) if profile == "sntp" else (2, 3, 4)
    req = {"profile": profile, "host": host, "port": port, "versions": list(versions), "mode": 3}
    results: dict[str, Any] = {}
    errors: list[str] = []
    for ver in versions:
        try:
            reply = query_ntp_once(host, port, version=ver, timeout_s=3.0)
            ver_errors = _validate_reply(reply, expected_version=ver, expected_stratum=config["stratum"], profile=profile)
            results[f"v{ver}"] = {
                "version": reply["version"],
                "mode": reply["mode"],
                "stratum": reply["stratum"],
                "leap": reply["leap"],
                "ref_id": reply["ref_id"],
                "orig_matches": reply["orig_matches"],
                "tx_timestamp": reply["tx_timestamp"],
            }
            for err in ver_errors:
                errors.append(f"v{ver}: {err}")
        except Exception as exc:  # noqa: BLE001
            results[f"v{ver}"] = {"error": str(exc)}
            errors.append(f"v{ver}: {exc}")
    return {
        "name": "VERSION_COMPAT",
        "passed": not errors,
        "seconds": round(time.monotonic() - started, 4),
        "error": "; ".join(errors) if errors else None,
        "request": req,
        "response": results,
    }


def check_protocol_edge(host: str, port: int, profile: str, config: dict[str, Any]) -> dict[str, Any]:
    """Send a truncated 8-byte datagram (<48B) and verify chronyd stays healthy for a subsequent v4 query."""
    started = time.monotonic()
    malformed = b"\x23\x00\x00\x00\x00\x00\x00\x00"
    req = {
        "profile": profile,
        "host": host,
        "port": port,
        "malformed_bytes": len(malformed),
        "followup_version": 4,
    }
    try:
        unexpected_reply_len: int | None = None
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
            sock.settimeout(0.25)
            sock.sendto(malformed, (host, port))
            try:
                data, _ = sock.recvfrom(256)
                unexpected_reply_len = len(data)
            except socket.timeout:
                pass

        followup = query_ntp_once(host, port, version=4, timeout_s=3.0)
        errors = _validate_reply(followup, expected_version=4, expected_stratum=config["stratum"], profile=profile)
        if unexpected_reply_len is not None:
            errors.append(f"server unexpectedly replied ({unexpected_reply_len} bytes) to 8-byte truncated packet")
        return {
            "name": "PROTOCOL_EDGE",
            "passed": not errors,
            "seconds": round(time.monotonic() - started, 4),
            "error": "; ".join(errors) if errors else None,
            "request": req,
            "response": {
                "truncated_dropped": unexpected_reply_len is None,
                "followup_mode": followup["mode"],
                "followup_version": followup["version"],
                "followup_stratum": followup["stratum"],
                "followup_orig_matches": followup["orig_matches"],
                "followup_tx_timestamp": followup["tx_timestamp"],
            },
        }
    except Exception as exc:  # noqa: BLE001
        return {
            "name": "PROTOCOL_EDGE",
            "passed": False,
            "seconds": round(time.monotonic() - started, 4),
            "error": str(exc),
            "request": req,
        }


def run_verification(
    host: str,
    port: int,
    profile: str,
    method: str,
    path: str,
    raw_config: dict[str, Any],
) -> dict[str, Any]:
    config = validate_server_config(raw_config)
    started = time.monotonic()
    checks: list[dict[str, Any]] = []

    if method == "TIME_QUERY":
        checks.append(check_time_query(host, port, profile, config))
    elif method == "VERSION_COMPAT":
        checks.append(check_version_compat(host, port, profile, config))
    elif method == "PROTOCOL_EDGE":
        checks.append(check_protocol_edge(host, port, profile, config))
    elif method == "ALL":
        checks.append(check_time_query(host, port, profile, config))
        checks.append(check_version_compat(host, port, profile, config))
        checks.append(check_protocol_edge(host, port, profile, config))
    else:
        raise ValueError(f"unsupported verification method: {method}")

    passed_count = sum(1 for item in checks if item["passed"])
    failed_count = len(checks) - passed_count
    return {
        "passed": failed_count == 0,
        "profile": profile,
        "method": method,
        "path": path,
        "seconds": round(time.monotonic() - started, 4),
        "checks": checks,
        "summary": {
            "total": len(checks),
            "passed": passed_count,
            "failed": failed_count,
        },
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="NTP/SNTP verification client")
    parser.add_argument("--profile", choices=("ntp", "sntp"), required=True)
    parser.add_argument("--host", required=True)
    parser.add_argument("--port", type=int, required=True)
    parser.add_argument("--path", default="ntp-udp")
    parser.add_argument("--method", default="ALL")
    parser.add_argument("--config-json", required=True)
    parser.add_argument("--health", action="store_true")
    args = parser.parse_args(argv)

    config = validate_server_config(json.loads(args.config_json))
    if args.health:
        report = check_health(args.host, args.port, args.profile, config)
    else:
        report = run_verification(args.host, args.port, args.profile, args.method, args.path, config)

    sys.stdout.write(json.dumps(report, ensure_ascii=False) + "\n")
    sys.stdout.flush()
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
