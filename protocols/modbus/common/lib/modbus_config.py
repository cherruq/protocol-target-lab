"""Strict validation and shared constants for Modbus server and client workers."""
from __future__ import annotations

import ipaddress

SERVER_REQUIRED_FIELDS = frozenset(
    {
        "bind_ip",
        "port",
        "unit_id",
        "allow_write",
        "holding_register_seed",
        "max_connections",
        "response_mode",
    }
)

RESPONSE_MODES = ("normal", "illegal_function", "slave_busy")
FRAMER_NAMES = ("socket", "rtu", "ascii")

# Unmodified pymodbus 3.17.0 enforces 1 <= max_connections <= 100 in ModbusBaseServer.
MIN_CONNECTIONS = 1
MAX_CONNECTIONS = 100
MIN_UNIT_ID = 1
MAX_UNIT_ID = 247
MIN_SEED_LEN = 1
MAX_SEED_LEN = 16

# Deterministic non-holding banks exposed by every Modbus server role.
DEFAULT_COILS: tuple[bool, ...] = (
    True,
    False,
    True,
    False,
    True,
    False,
    True,
    False,
    False,
    False,
    False,
    False,
    False,
    False,
    False,
    False,
)
DEFAULT_DISCRETE_INPUTS: tuple[bool, ...] = (
    True,
    True,
    False,
    False,
    True,
    False,
    True,
    False,
    False,
    False,
    False,
    False,
    False,
    False,
    False,
    False,
)
DEFAULT_INPUT_REGISTERS: tuple[int, ...] = (1001, 1002, 1003, 1004)

# Active TCP client limits and function codes.
CLIENT_FUNCTIONS = (
    "fc01_read_coils",
    "fc02_read_discrete_inputs",
    "fc03_read_holding_registers",
    "fc04_read_input_registers",
    "fc05_write_single_coil",
    "fc06_write_single_register",
)
CLIENT_REQUIRED_FIELDS = frozenset(
    {
        "host",
        "port",
        "unit_id",
        "function_code",
        "address",
        "quantity",
        "write_value",
        "timeout_ms",
        "count",
        "interval_ms",
    }
)
MAX_READ_QUANTITY = 125
MIN_TIMEOUT_MS = 200
MAX_TIMEOUT_MS = 15000
MIN_COUNT = 1
MAX_COUNT = 100
MIN_INTERVAL_MS = 0
MAX_INTERVAL_MS = 5000


def _is_int(value: object) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def validate_bind_ip(value: object) -> str:
    if not isinstance(value, str) or value != value.strip() or not value:
        raise ValueError("bind_ip must be a valid IPv4 address")
    try:
        addr = ipaddress.IPv4Address(value)
    except ValueError as exc:
        raise ValueError("bind_ip must be a valid IPv4 address") from exc
    if addr.is_multicast or str(addr) == "255.255.255.255":
        raise ValueError("bind_ip cannot be multicast or broadcast")
    return str(addr)


def validate_server_config(raw: object) -> dict[str, object]:
    if not isinstance(raw, dict):
        raise ValueError("config must be a JSON object")
    keys = set(raw.keys())
    unknown = keys - SERVER_REQUIRED_FIELDS
    if unknown:
        raise ValueError(f"unknown configuration fields: {sorted(unknown)}")
    missing = SERVER_REQUIRED_FIELDS - keys
    if missing:
        raise ValueError(f"missing configuration fields: {sorted(missing)}")

    bind_ip = validate_bind_ip(raw["bind_ip"])

    port = raw["port"]
    if not _is_int(port) or not (1 <= port <= 65535):
        raise ValueError("port must be an integer between 1 and 65535")

    unit_id = raw["unit_id"]
    if not _is_int(unit_id) or not (MIN_UNIT_ID <= unit_id <= MAX_UNIT_ID):
        raise ValueError(f"unit_id must be an integer between {MIN_UNIT_ID} and {MAX_UNIT_ID}")

    allow_write = raw["allow_write"]
    if not isinstance(allow_write, bool):
        raise ValueError("allow_write must be a boolean")

    seed_raw = raw["holding_register_seed"]
    if (
        not isinstance(seed_raw, list)
        or not (MIN_SEED_LEN <= len(seed_raw) <= MAX_SEED_LEN)
    ):
        raise ValueError(
            f"holding_register_seed must be an array of {MIN_SEED_LEN} to {MAX_SEED_LEN} integers"
        )
    seed: list[int] = []
    for item in seed_raw:
        if not _is_int(item) or not (0 <= item <= 65535):
            raise ValueError("holding_register_seed entries must be integers in 0..=65535")
        seed.append(int(item))

    max_connections = raw["max_connections"]
    if not _is_int(max_connections) or not (
        MIN_CONNECTIONS <= max_connections <= MAX_CONNECTIONS
    ):
        raise ValueError(
            f"max_connections must be an integer between {MIN_CONNECTIONS} and {MAX_CONNECTIONS}"
        )

    response_mode = raw["response_mode"]
    if not isinstance(response_mode, str) or response_mode not in RESPONSE_MODES:
        raise ValueError(f"response_mode must be one of {RESPONSE_MODES}")

    return {
        "bind_ip": bind_ip,
        "port": int(port),
        "unit_id": int(unit_id),
        "allow_write": allow_write,
        "holding_register_seed": seed,
        "max_connections": int(max_connections),
        "response_mode": response_mode,
    }


def validate_host(value: object) -> str:
    if not isinstance(value, str) or not value or value != value.strip() or len(value) > 253:
        raise ValueError("host must be a non-empty IPv4/IPv6 address or hostname")
    if any(ch.isspace() or ord(ch) < 32 or ord(ch) == 127 for ch in value):
        raise ValueError("host cannot contain whitespace or control characters")
    if "/" in value or "@" in value or "\\" in value:
        raise ValueError("host must be a bare host or IP address without scheme or path")
    try:
        ip = ipaddress.ip_address(value)
        if ip.is_unspecified or ip.is_multicast or str(ip) == "255.255.255.255":
            raise ValueError("host cannot be wildcard, multicast, or broadcast")
        return str(ip)
    except ValueError as exc:
        if "cannot be wildcard" in str(exc):
            raise
    # Validate DNS hostname labels.
    labels = value.rstrip(".").split(".")
    if not labels or any(
        not label
        or len(label) > 63
        or label.startswith("-")
        or label.endswith("-")
        or not all(ch.isalnum() or ch == "-" for ch in label)
        for label in labels
    ):
        raise ValueError("host must be a valid IP address or hostname")
    return value


def validate_client_form(raw: object) -> dict[str, object]:
    if not isinstance(raw, dict):
        raise ValueError("request must be a JSON object")
    keys = set(raw.keys())
    unknown = keys - CLIENT_REQUIRED_FIELDS
    if unknown:
        raise ValueError(f"unknown request fields: {sorted(unknown)}")
    missing = CLIENT_REQUIRED_FIELDS - keys
    if missing:
        raise ValueError(f"missing request fields: {sorted(missing)}")

    host = validate_host(raw["host"])

    port = raw["port"]
    if not _is_int(port) or not (1 <= port <= 65535):
        raise ValueError("port must be an integer between 1 and 65535")

    unit_id = raw["unit_id"]
    if not _is_int(unit_id) or not (MIN_UNIT_ID <= unit_id <= MAX_UNIT_ID):
        raise ValueError(f"unit_id must be an integer between {MIN_UNIT_ID} and {MAX_UNIT_ID}")

    function_code = raw["function_code"]
    if not isinstance(function_code, str) or function_code not in CLIENT_FUNCTIONS:
        raise ValueError(f"function_code must be one of {CLIENT_FUNCTIONS}")

    address = raw["address"]
    if not _is_int(address) or not (0 <= address <= 65535):
        raise ValueError("address must be an integer between 0 and 65535")

    quantity = raw["quantity"]
    if not _is_int(quantity) or not (1 <= quantity <= MAX_READ_QUANTITY):
        raise ValueError(f"quantity must be an integer between 1 and {MAX_READ_QUANTITY}")
    if function_code in ("fc01_read_coils", "fc02_read_discrete_inputs", "fc03_read_holding_registers", "fc04_read_input_registers"):
        if int(address) + int(quantity) > 65536:
            raise ValueError("address + quantity must not exceed 65536")

    write_value = raw["write_value"]
    if function_code == "fc05_write_single_coil":
        if not isinstance(write_value, bool):
            raise ValueError("write_value must be a boolean for fc05_write_single_coil")
        normalized_write: bool | int = write_value
    elif function_code == "fc06_write_single_register":
        if not _is_int(write_value) or not (0 <= write_value <= 65535):
            raise ValueError("write_value must be an integer in 0..=65535 for fc06_write_single_register")
        normalized_write = int(write_value)
    else:
        if isinstance(write_value, bool):
            normalized_write = write_value
        elif _is_int(write_value) and 0 <= write_value <= 65535:
            normalized_write = int(write_value)
        else:
            raise ValueError("write_value must be a boolean or integer in 0..=65535")

    timeout_ms = raw["timeout_ms"]
    if not _is_int(timeout_ms) or not (MIN_TIMEOUT_MS <= timeout_ms <= MAX_TIMEOUT_MS):
        raise ValueError(f"timeout_ms must be an integer between {MIN_TIMEOUT_MS} and {MAX_TIMEOUT_MS}")

    count = raw["count"]
    if not _is_int(count) or not (MIN_COUNT <= count <= MAX_COUNT):
        raise ValueError(f"count must be an integer between {MIN_COUNT} and {MAX_COUNT}")

    interval_ms = raw["interval_ms"]
    if not _is_int(interval_ms) or not (MIN_INTERVAL_MS <= interval_ms <= MAX_INTERVAL_MS):
        raise ValueError(f"interval_ms must be an integer between {MIN_INTERVAL_MS} and {MAX_INTERVAL_MS}")

    return {
        "host": host,
        "port": int(port),
        "unit_id": int(unit_id),
        "function_code": function_code,
        "address": int(address),
        "quantity": int(quantity),
        "write_value": normalized_write,
        "timeout_ms": int(timeout_ms),
        "count": int(count),
        "interval_ms": int(interval_ms),
    }
