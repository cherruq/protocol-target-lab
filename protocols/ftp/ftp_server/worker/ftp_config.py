#!/usr/bin/env python3
"""Shared FTP Server configuration validation and deterministic fixture definitions."""
from __future__ import annotations

import ipaddress
from typing import Any

MIN_PORT = 1
MAX_PORT = 65535
MIN_PASSIVE_PORT = 1024
MAX_PASSIVE_SPAN = 64
MIN_FILE_BYTES = 1024
MAX_FILE_BYTES = 1024 * 1024
MAX_CONNECTIONS = 128
MAX_BANNER_LEN = 128
MAX_CREDENTIAL_LEN = 64
MAX_ROOT_ENTRIES = 64

REQUIRED_FIELDS = frozenset(
    {
        "bind_ip",
        "port",
        "passive_port_start",
        "passive_port_end",
        "masquerade_address",
        "banner",
        "anonymous_enabled",
        "allow_write",
        "username",
        "password",
        "max_file_bytes",
        "max_connections",
    }
)

# Deterministic fixture files seeded into the isolated per-session container root.
FIXTURE_README_PATH = "README.txt"
FIXTURE_README_BYTES = b"Protocol Target Lab FTP fixture.\nRFC 959 target ready.\n"
FIXTURE_SAMPLE_PATH = "sample.bin"
FIXTURE_SAMPLE_BYTES = bytes(range(256))
FIXTURE_PUB_DIR = "pub"
FIXTURE_PUB_HELLO_PATH = "pub/hello.txt"
FIXTURE_PUB_HELLO_BYTES = b"Hello from Protocol Target Lab FTP pub directory.\n"


def _require_int(value: object, name: str, lo: int, hi: int) -> int:
    if isinstance(value, bool) or not isinstance(value, int) or not (lo <= value <= hi):
        raise ValueError(f"config.{name}: expected integer in {lo}..={hi}")
    return value


def _require_bool(value: object, name: str) -> bool:
    if not isinstance(value, bool):
        raise ValueError(f"config.{name}: expected boolean")
    return value


def _validate_ipv4(value: object, name: str, *, allow_empty: bool = False, allow_unspecified: bool = True) -> str:
    if not isinstance(value, str):
        raise ValueError(f"config.{name}: expected IPv4 string")
    if allow_empty and value == "":
        return ""
    try:
        ip = ipaddress.IPv4Address(value)
    except ValueError as exc:
        raise ValueError(f"config.{name}: invalid IPv4 address") from exc
    if ip.is_multicast or str(ip) == "255.255.255.255":
        raise ValueError(f"config.{name}: expected a unicast IPv4 address")
    if not allow_unspecified and ip.is_unspecified:
        raise ValueError(f"config.{name}: must not be 0.0.0.0")
    return value


def _validate_banner(value: object) -> str:
    if not isinstance(value, str) or not (1 <= len(value) <= MAX_BANNER_LEN):
        raise ValueError(f"config.banner: expected 1..{MAX_BANNER_LEN} printable ASCII characters")
    if not value.strip():
        raise ValueError("config.banner: must not be blank")
    if not all(0x20 <= ord(ch) <= 0x7E for ch in value):
        raise ValueError("config.banner: must contain only printable ASCII characters without CR/LF")
    return value


def _validate_credential(value: object, name: str) -> str:
    if not isinstance(value, str) or not (1 <= len(value) <= MAX_CREDENTIAL_LEN):
        raise ValueError(f"config.{name}: expected 1..{MAX_CREDENTIAL_LEN} printable ASCII characters")
    if not all(0x21 <= ord(ch) <= 0x7E for ch in value):
        raise ValueError(f"config.{name}: must contain only visible ASCII characters without whitespace")
    return value


def validate_config(raw: Any) -> dict[str, object]:
    """Validate and return a normalized strict copy of the FTP server config."""
    if not isinstance(raw, dict):
        raise ValueError("config: expected JSON object")
    keys = set(raw.keys())
    unknown = sorted(keys - REQUIRED_FIELDS)
    if unknown:
        raise ValueError(f"config: unexpected fields: {', '.join(unknown)}")
    missing = sorted(REQUIRED_FIELDS - keys)
    if missing:
        raise ValueError(f"config: missing fields: {', '.join(missing)}")

    bind_ip = _validate_ipv4(raw["bind_ip"], "bind_ip", allow_empty=False, allow_unspecified=True)
    port = _require_int(raw["port"], "port", MIN_PORT, MAX_PORT)
    passive_start = _require_int(raw["passive_port_start"], "passive_port_start", MIN_PASSIVE_PORT, MAX_PORT)
    passive_end = _require_int(raw["passive_port_end"], "passive_port_end", MIN_PASSIVE_PORT, MAX_PORT)
    if passive_start > passive_end:
        raise ValueError("config.passive_port_start: must be <= passive_port_end")
    if passive_end - passive_start + 1 > MAX_PASSIVE_SPAN:
        raise ValueError(f"config.passive_port_end: passive port span must be at most {MAX_PASSIVE_SPAN} ports")
    if passive_start <= port <= passive_end:
        raise ValueError("config.port: control port must not overlap passive_port_start..=passive_port_end")

    masquerade_address = _validate_ipv4(
        raw["masquerade_address"],
        "masquerade_address",
        allow_empty=True,
        allow_unspecified=False,
    )
    banner = _validate_banner(raw["banner"])
    anonymous_enabled = _require_bool(raw["anonymous_enabled"], "anonymous_enabled")
    allow_write = _require_bool(raw["allow_write"], "allow_write")
    username = _validate_credential(raw["username"], "username")
    if username.lower() == "anonymous":
        raise ValueError("config.username: must not be 'anonymous' (reserved for anonymous login)")
    password = _validate_credential(raw["password"], "password")
    max_file_bytes = _require_int(raw["max_file_bytes"], "max_file_bytes", MIN_FILE_BYTES, MAX_FILE_BYTES)
    max_connections = _require_int(raw["max_connections"], "max_connections", 1, MAX_CONNECTIONS)

    return {
        "bind_ip": bind_ip,
        "port": port,
        "passive_port_start": passive_start,
        "passive_port_end": passive_end,
        "masquerade_address": masquerade_address,
        "banner": banner,
        "anonymous_enabled": anonymous_enabled,
        "allow_write": allow_write,
        "username": username,
        "password": password,
        "max_file_bytes": max_file_bytes,
        "max_connections": max_connections,
    }


def redacted_config(config: dict[str, object]) -> dict[str, object]:
    """Return a copy of the validated config with password redacted for logs/reports."""
    out = dict(config)
    out["password"] = "[REDACTED]"
    return out
