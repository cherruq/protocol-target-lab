"""Strict SMTP Server configuration validation and shared runtime helpers."""
from __future__ import annotations

import ipaddress
from pathlib import Path
import re

AUTH_MODES = ("none", "optional", "required")
RESPONSE_MODES = ("accept", "reject_rcpt", "tempfail_data")
MIN_MESSAGE_BYTES = 1024
MAX_MESSAGE_BYTES = 1024 * 1024
MAX_CONNECTIONS = 128
MAX_HOSTNAME_LEN = 253
MAX_CREDENTIAL_LEN = 64

REQUIRED_KEYS = frozenset(
    {
        "bind_ip",
        "port",
        "hostname",
        "starttls_enabled",
        "auth_mode",
        "username",
        "password",
        "max_message_bytes",
        "max_connections",
        "response_mode",
    }
)

HOSTNAME_RE = re.compile(
    r"^[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?"
    r"(?:\.[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?)*$"
)


def valid_hostname(value: str) -> bool:
    return (
        isinstance(value, str)
        and 1 <= len(value) <= MAX_HOSTNAME_LEN
        and value.isascii()
        and HOSTNAME_RE.fullmatch(value) is not None
    )


def valid_credential(value: str) -> bool:
    return (
        isinstance(value, str)
        and 1 <= len(value) <= MAX_CREDENTIAL_LEN
        and all(0x21 <= ord(ch) <= 0x7E for ch in value)
    )


def _require_int(value: object, name: str, minimum: int, maximum: int) -> int:
    if isinstance(value, bool) or not isinstance(value, int):
        raise ValueError(f"{name}: expected integer")
    if not (minimum <= value <= maximum):
        raise ValueError(f"{name}: must be between {minimum} and {maximum}")
    return value


def validate_config(raw: object) -> dict[str, object]:
    if not isinstance(raw, dict):
        raise ValueError("config must be a JSON object")
    keys = set(raw.keys())
    unknown = sorted(keys - REQUIRED_KEYS)
    if unknown:
        raise ValueError(f"unknown configuration fields: {', '.join(unknown)}")
    missing = sorted(REQUIRED_KEYS - keys)
    if missing:
        raise ValueError(f"missing configuration fields: {', '.join(missing)}")

    bind_ip = raw["bind_ip"]
    if not isinstance(bind_ip, str):
        raise ValueError("bind_ip: expected IPv4 string")
    try:
        ip = ipaddress.IPv4Address(bind_ip)
    except ValueError as exc:
        raise ValueError("bind_ip: expected valid IPv4 address") from exc
    if ip.is_multicast or str(ip) == "255.255.255.255":
        raise ValueError("bind_ip: expected unicast IPv4 or 0.0.0.0")

    port = _require_int(raw["port"], "port", 1, 65535)

    hostname = raw["hostname"]
    if not isinstance(hostname, str) or not valid_hostname(hostname):
        raise ValueError("hostname: expected valid ASCII DNS hostname (1..253 chars)")

    starttls_enabled = raw["starttls_enabled"]
    if not isinstance(starttls_enabled, bool):
        raise ValueError("starttls_enabled: expected boolean")

    auth_mode = raw["auth_mode"]
    if not isinstance(auth_mode, str) or auth_mode not in AUTH_MODES:
        raise ValueError(f"auth_mode: must be one of {', '.join(AUTH_MODES)}")

    username = raw["username"]
    if not isinstance(username, str) or not valid_credential(username):
        raise ValueError("username: expected 1..64 printable ASCII characters without whitespace")

    password = raw["password"]
    if not isinstance(password, str) or not valid_credential(password):
        raise ValueError("password: expected 1..64 printable ASCII characters without whitespace")

    max_message_bytes = _require_int(
        raw["max_message_bytes"], "max_message_bytes", MIN_MESSAGE_BYTES, MAX_MESSAGE_BYTES
    )
    max_connections = _require_int(
        raw["max_connections"], "max_connections", 1, MAX_CONNECTIONS
    )

    response_mode = raw["response_mode"]
    if not isinstance(response_mode, str) or response_mode not in RESPONSE_MODES:
        raise ValueError(f"response_mode: must be one of {', '.join(RESPONSE_MODES)}")

    return {
        "bind_ip": str(ip),
        "port": port,
        "hostname": hostname,
        "starttls_enabled": starttls_enabled,
        "auth_mode": auth_mode,
        "username": username,
        "password": password,
        "max_message_bytes": max_message_bytes,
        "max_connections": max_connections,
        "response_mode": response_mode,
    }


def redacted_config(config: dict[str, object]) -> dict[str, object]:
    """Return a log-safe copy of config with credentials redacted."""
    safe = dict(config)
    safe["password"] = "[REDACTED]"
    return safe


def tls_file(name: str) -> Path:
    """Locate shared laboratory TLS material in runtime container or source tree."""
    here = Path(__file__).resolve().parent
    candidates = [here / "tls" / name]
    if len(here.parents) > 3:
        candidates.append(here.parents[3] / "shared" / "tls" / name)
    for path in candidates:
        if path.is_file():
            return path
    raise FileNotFoundError(f"TLS asset not found: {name}")
