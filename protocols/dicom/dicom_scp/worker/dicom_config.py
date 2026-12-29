"""Strict DICOM SCP configuration validation and shared runtime helpers."""
from __future__ import annotations

import ipaddress
from pathlib import Path

RESPONSE_MODES = ("normal", "store_out_of_resources", "echo_error")
MIN_ASSOCIATIONS = 1
MAX_ASSOCIATIONS = 64
MIN_PDU_SIZE = 4096
MAX_PDU_SIZE = 131072
MIN_DATASET_BYTES = 4096
MAX_DATASET_BYTES = 4194304
MAX_AE_TITLE_LEN = 16

REQUIRED_KEYS = frozenset(
    {
        "bind_ip",
        "port",
        "ae_title",
        "require_called_ae",
        "tls_enabled",
        "maximum_associations",
        "maximum_pdu_size",
        "max_dataset_bytes",
        "response_mode",
    }
)


def valid_ae_title(value: str) -> bool:
    """Validate DICOM AE Title: 1..16 printable ASCII chars, no leading/trailing space or backslash."""
    return (
        isinstance(value, str)
        and 1 <= len(value) <= MAX_AE_TITLE_LEN
        and value.strip() == value
        and all(0x20 <= ord(ch) <= 0x7E and ch != "\\" for ch in value)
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

    ae_title = raw["ae_title"]
    if not isinstance(ae_title, str) or not valid_ae_title(ae_title):
        raise ValueError(
            "ae_title: must be 1..16 printable ASCII chars without leading/trailing spaces or backslash"
        )

    require_called_ae = raw["require_called_ae"]
    if not isinstance(require_called_ae, bool):
        raise ValueError("require_called_ae: expected boolean")

    tls_enabled = raw["tls_enabled"]
    if not isinstance(tls_enabled, bool):
        raise ValueError("tls_enabled: expected boolean")

    maximum_associations = _require_int(
        raw["maximum_associations"],
        "maximum_associations",
        MIN_ASSOCIATIONS,
        MAX_ASSOCIATIONS,
    )
    maximum_pdu_size = _require_int(
        raw["maximum_pdu_size"],
        "maximum_pdu_size",
        MIN_PDU_SIZE,
        MAX_PDU_SIZE,
    )
    max_dataset_bytes = _require_int(
        raw["max_dataset_bytes"],
        "max_dataset_bytes",
        MIN_DATASET_BYTES,
        MAX_DATASET_BYTES,
    )

    response_mode = raw["response_mode"]
    if not isinstance(response_mode, str) or response_mode not in RESPONSE_MODES:
        raise ValueError(f"response_mode: must be one of {', '.join(RESPONSE_MODES)}")

    return {
        "bind_ip": str(ip),
        "port": port,
        "ae_title": ae_title,
        "require_called_ae": require_called_ae,
        "tls_enabled": tls_enabled,
        "maximum_associations": maximum_associations,
        "maximum_pdu_size": maximum_pdu_size,
        "max_dataset_bytes": max_dataset_bytes,
        "response_mode": response_mode,
    }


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
