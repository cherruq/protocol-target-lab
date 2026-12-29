"""Pure-Python IEEE 802.1AB LLDPDU wire codec, config validation, and lldpcli JSON parsing."""

from __future__ import annotations

import hashlib
import json
import re
import struct
from typing import Any

LLDP_ETHERTYPE = 0x88CC
LLDP_NEAREST_BRIDGE_MAC = "01:80:c2:00:00:0e"

TLV_END = 0
TLV_CHASSIS_ID = 1
TLV_PORT_ID = 2
TLV_TTL = 3
TLV_PORT_DESCRIPTION = 4
TLV_SYSTEM_NAME = 5
TLV_SYSTEM_DESCRIPTION = 6
TLV_SYSTEM_CAPABILITIES = 7
TLV_MANAGEMENT_ADDRESS = 8
TLV_ORG_SPECIFIC = 127

CHASSIS_SUBTYPE_MAC = 4
CHASSIS_SUBTYPE_LOCAL = 7

PORT_SUBTYPE_IFALIAS = 1
PORT_SUBTYPE_MAC = 3
PORT_SUBTYPE_IFNAME = 5
PORT_SUBTYPE_LOCAL = 7

SYSTEM_NAME_RE = re.compile(r"^[A-Za-z0-9._-]{1,64}$")
MAC_RE = re.compile(r"^[0-9a-fA-F]{2}(:[0-9a-fA-F]{2}){5}$")
FORBIDDEN_TEXT_CHARS = set("\"'\\;$|&<>(){}`?")

REQUIRED_CONFIG_KEYS = frozenset(
    {
        "system_name",
        "system_description",
        "port_description",
        "tx_interval",
        "tx_hold",
        "receive_only",
        "agent_mac",
        "test_peer_mac",
    }
)


class LldpWireError(ValueError):
    """Raised when an Ethernet frame or LLDPDU violates IEEE 802.1AB structure."""


class LldpConfigError(ValueError):
    """Raised when an LLDP configuration object fails strict validation."""


def normalize_mac(value: Any, field: str = "mac") -> str:
    if not isinstance(value, str) or not MAC_RE.fullmatch(value):
        raise LldpConfigError(f"{field}: expected six colon-separated hex octets")
    raw = bytes(int(part, 16) for part in value.split(":"))
    if (raw[0] & 1) != 0 or raw == b"\x00" * 6:
        raise LldpConfigError(f"{field}: nonzero unicast MAC required")
    return value.lower()


def mac_to_bytes(mac: str) -> bytes:
    if not isinstance(mac, str) or not MAC_RE.fullmatch(mac):
        raise LldpWireError(f"invalid MAC address: {mac!r}")
    return bytes(int(part, 16) for part in mac.split(":"))


def bytes_to_mac(raw: bytes) -> str:
    if len(raw) != 6:
        raise LldpWireError(f"expected 6 MAC bytes, got {len(raw)}")
    return ":".join(f"{b:02x}" for b in raw)


def _validate_safe_text(value: Any, field: str, max_len: int) -> str:
    if not isinstance(value, str):
        raise LldpConfigError(f"{field}: string required")
    if not value or value != value.strip() or len(value) > max_len:
        raise LldpConfigError(
            f"{field}: 1..{max_len} printable ASCII characters without leading/trailing whitespace required"
        )
    for ch in value:
        code = ord(ch)
        if code < 0x20 or code > 0x7E or ch in FORBIDDEN_TEXT_CHARS:
            raise LldpConfigError(
                f"{field}: contains disallowed control, quote, or shell character"
            )
    return value


def validate_config(raw: Any) -> dict[str, Any]:
    if not isinstance(raw, dict):
        raise LldpConfigError("config must be a JSON object")
    keys = set(raw.keys())
    if keys != REQUIRED_CONFIG_KEYS:
        extra = sorted(keys - REQUIRED_CONFIG_KEYS)
        missing = sorted(REQUIRED_CONFIG_KEYS - keys)
        raise LldpConfigError(
            f"config keys mismatch (missing={missing}, unknown={extra})"
        )

    system_name = raw["system_name"]
    if not isinstance(system_name, str) or not SYSTEM_NAME_RE.fullmatch(system_name):
        raise LldpConfigError(
            "system_name: 1..64 ASCII letters, digits, '.', '_', or '-' required"
        )

    system_description = _validate_safe_text(
        raw["system_description"], "system_description", 128
    )
    port_description = _validate_safe_text(
        raw["port_description"], "port_description", 64
    )

    tx_interval = raw["tx_interval"]
    if isinstance(tx_interval, bool) or not isinstance(tx_interval, int) or not (1 <= tx_interval <= 300):
        raise LldpConfigError("tx_interval: integer 1..300 required")

    tx_hold = raw["tx_hold"]
    if isinstance(tx_hold, bool) or not isinstance(tx_hold, int) or not (2 <= tx_hold <= 10):
        raise LldpConfigError("tx_hold: integer 2..10 required")

    receive_only = raw["receive_only"]
    if not isinstance(receive_only, bool):
        raise LldpConfigError("receive_only: boolean required")

    agent_mac = normalize_mac(raw["agent_mac"], "agent_mac")
    test_peer_mac = normalize_mac(raw["test_peer_mac"], "test_peer_mac")
    if agent_mac == test_peer_mac:
        raise LldpConfigError("agent_mac and test_peer_mac must differ")

    return {
        "system_name": system_name,
        "system_description": system_description,
        "port_description": port_description,
        "tx_interval": tx_interval,
        "tx_hold": tx_hold,
        "receive_only": receive_only,
        "agent_mac": agent_mac,
        "test_peer_mac": test_peer_mac,
    }


def config_sha256(config: dict[str, Any]) -> str:
    """Compute canonical SHA-256 matching Rust serde_json::to_value(&LldpConfig)."""
    ordered = {
        "system_name": config["system_name"],
        "system_description": config["system_description"],
        "port_description": config["port_description"],
        "tx_interval": config["tx_interval"],
        "tx_hold": config["tx_hold"],
        "receive_only": config["receive_only"],
        "agent_mac": config["agent_mac"],
        "test_peer_mac": config["test_peer_mac"],
    }
    encoded = json.dumps(
        ordered, sort_keys=True, separators=(",", ":"), ensure_ascii=False
    ).encode("utf-8")
    return hashlib.sha256(encoded).hexdigest()


def encode_tlv(tlv_type: int, value: bytes) -> bytes:
    if not (0 <= tlv_type <= 127):
        raise LldpWireError(f"TLV type out of range: {tlv_type}")
    if len(value) > 511:
        raise LldpWireError(f"TLV length exceeds 511 bytes: {len(value)}")
    header = (tlv_type << 9) | len(value)
    return struct.pack("!H", header) + value


def encode_lldpdu(
    *,
    chassis_id: str,
    port_id: str,
    ttl: int,
    chassis_subtype: int = CHASSIS_SUBTYPE_MAC,
    port_subtype: int = PORT_SUBTYPE_IFNAME,
    port_description: str | None = None,
    system_name: str | None = None,
    system_description: str | None = None,
) -> bytes:
    if isinstance(ttl, bool) or not isinstance(ttl, int) or not (0 <= ttl <= 65535):
        raise LldpWireError(f"TTL out of range: {ttl!r}")

    if chassis_subtype == CHASSIS_SUBTYPE_MAC:
        chassis_bytes = mac_to_bytes(chassis_id)
    else:
        chassis_bytes = chassis_id.encode("utf-8")
    if not (1 <= len(chassis_bytes) <= 255):
        raise LldpWireError("Chassis ID value must be 1..255 bytes")

    if port_subtype == PORT_SUBTYPE_MAC:
        port_bytes = mac_to_bytes(port_id)
    else:
        port_bytes = port_id.encode("utf-8")
    if not (1 <= len(port_bytes) <= 255):
        raise LldpWireError("Port ID value must be 1..255 bytes")

    parts = [
        encode_tlv(TLV_CHASSIS_ID, bytes([chassis_subtype]) + chassis_bytes),
        encode_tlv(TLV_PORT_ID, bytes([port_subtype]) + port_bytes),
        encode_tlv(TLV_TTL, struct.pack("!H", ttl)),
    ]
    if port_description is not None:
        parts.append(encode_tlv(TLV_PORT_DESCRIPTION, port_description.encode("utf-8")))
    if system_name is not None:
        parts.append(encode_tlv(TLV_SYSTEM_NAME, system_name.encode("utf-8")))
    if system_description is not None:
        parts.append(encode_tlv(TLV_SYSTEM_DESCRIPTION, system_description.encode("utf-8")))
    parts.append(encode_tlv(TLV_END, b""))
    return b"".join(parts)


def encode_ethernet_frame(
    src_mac: str,
    payload: bytes,
    dst_mac: str = LLDP_NEAREST_BRIDGE_MAC,
) -> bytes:
    header = mac_to_bytes(dst_mac) + mac_to_bytes(src_mac) + struct.pack("!H", LLDP_ETHERTYPE)
    if len(payload) < 46:
        payload = payload + b"\x00" * (46 - len(payload))
    return header + payload


def build_shutdown_frame(
    *,
    src_mac: str,
    chassis_id: str,
    port_id: str,
    chassis_subtype: int = CHASSIS_SUBTYPE_MAC,
    port_subtype: int = PORT_SUBTYPE_IFNAME,
) -> bytes:
    payload = encode_lldpdu(
        chassis_id=chassis_id,
        port_id=port_id,
        ttl=0,
        chassis_subtype=chassis_subtype,
        port_subtype=port_subtype,
    )
    return encode_ethernet_frame(src_mac=src_mac, payload=payload)


def build_malformed_frame(src_mac: str) -> bytes:
    """Build a truncated/invalid 0x88CC LLDP frame (declared TLV length > remaining bytes)."""
    # Chassis ID TLV claiming 128 bytes, but only 4 bytes follow and mandatory TLVs are absent.
    bad_header = struct.pack("!H", (TLV_CHASSIS_ID << 9) | 128)
    bad_payload = bad_header + bytes([CHASSIS_SUBTYPE_MAC, 0xDE, 0xAD, 0xBE])
    return (
        mac_to_bytes(LLDP_NEAREST_BRIDGE_MAC)
        + mac_to_bytes(src_mac)
        + struct.pack("!H", LLDP_ETHERTYPE)
        + bad_payload
    )


def _decode_id_value(subtype: int, raw: bytes, mac_subtype: int) -> str:
    if subtype == mac_subtype and len(raw) == 6:
        return bytes_to_mac(raw)
    try:
        return raw.decode("utf-8")
    except UnicodeDecodeError:
        return raw.hex()


def decode_lldpdu(payload: bytes) -> dict[str, Any]:
    if not isinstance(payload, (bytes, bytearray)) or len(payload) < 2:
        raise LldpWireError("LLDPDU too short")

    offset = 0
    tlvs: list[tuple[int, bytes]] = []
    saw_end = False

    while offset < len(payload):
        if offset + 2 > len(payload):
            raise LldpWireError("truncated TLV header")
        (header,) = struct.unpack("!H", payload[offset : offset + 2])
        offset += 2
        tlv_type = (header >> 9) & 0x7F
        tlv_len = header & 0x1FF
        if offset + tlv_len > len(payload):
            raise LldpWireError(
                f"truncated TLV type={tlv_type}: declared {tlv_len} bytes, {len(payload) - offset} remaining"
            )
        value = bytes(payload[offset : offset + tlv_len])
        offset += tlv_len
        if tlv_type == TLV_END:
            if tlv_len != 0:
                raise LldpWireError(f"End-of-LLDPDU TLV must have length 0, got {tlv_len}")
            saw_end = True
            break
        tlvs.append((tlv_type, value))

    if not saw_end:
        raise LldpWireError("missing End-of-LLDPDU TLV")
    if len(tlvs) < 3:
        raise LldpWireError("missing mandatory TLVs (Chassis ID, Port ID, TTL)")
    if tlvs[0][0] != TLV_CHASSIS_ID or tlvs[1][0] != TLV_PORT_ID or tlvs[2][0] != TLV_TTL:
        raise LldpWireError("mandatory TLVs must appear in order: Chassis ID, Port ID, TTL")

    chassis_val = tlvs[0][1]
    if len(chassis_val) < 2:
        raise LldpWireError("Chassis ID TLV too short")
    chassis_subtype = chassis_val[0]
    chassis_id = _decode_id_value(chassis_subtype, chassis_val[1:], CHASSIS_SUBTYPE_MAC)

    port_val = tlvs[1][1]
    if len(port_val) < 2:
        raise LldpWireError("Port ID TLV too short")
    port_subtype = port_val[0]
    port_id = _decode_id_value(port_subtype, port_val[1:], PORT_SUBTYPE_MAC)

    ttl_val = tlvs[2][1]
    if len(ttl_val) != 2:
        raise LldpWireError(f"TTL TLV must be 2 bytes, got {len(ttl_val)}")
    (ttl,) = struct.unpack("!H", ttl_val)

    result: dict[str, Any] = {
        "chassis_subtype": chassis_subtype,
        "chassis_id": chassis_id,
        "port_subtype": port_subtype,
        "port_id": port_id,
        "ttl": ttl,
        "port_description": None,
        "system_name": None,
        "system_description": None,
        "system_capabilities": None,
        "tlv_types": [t for t, _ in tlvs],
    }

    for tlv_type, value in tlvs[3:]:
        if tlv_type == TLV_PORT_DESCRIPTION:
            result["port_description"] = value.decode("utf-8", errors="replace")
        elif tlv_type == TLV_SYSTEM_NAME:
            result["system_name"] = value.decode("utf-8", errors="replace")
        elif tlv_type == TLV_SYSTEM_DESCRIPTION:
            result["system_description"] = value.decode("utf-8", errors="replace")
        elif tlv_type == TLV_SYSTEM_CAPABILITIES and len(value) == 4:
            supported, enabled = struct.unpack("!HH", value)
            result["system_capabilities"] = {"supported": supported, "enabled": enabled}

    return result


def decode_ethernet_frame(frame: bytes) -> dict[str, Any]:
    if not isinstance(frame, (bytes, bytearray)) or len(frame) < 14:
        raise LldpWireError("Ethernet frame shorter than 14-byte header")
    dst_mac = bytes_to_mac(bytes(frame[0:6]))
    src_mac = bytes_to_mac(bytes(frame[6:12]))
    (ethertype,) = struct.unpack("!H", frame[12:14])
    if ethertype != LLDP_ETHERTYPE:
        raise LldpWireError(f"unexpected EtherType 0x{ethertype:04x}, expected 0x88cc")
    lldpdu = decode_lldpdu(bytes(frame[14:]))
    return {
        "dst_mac": dst_mac,
        "src_mac": src_mac,
        "ethertype": ethertype,
        "frame_len": len(frame),
        **lldpdu,
    }


def _as_list(value: Any) -> list[Any]:
    if value is None:
        return []
    if isinstance(value, list):
        return value
    return [value]


def _extract_id(node: Any) -> tuple[str | None, str | None]:
    if isinstance(node, dict):
        return (
            str(node["type"]) if "type" in node else None,
            str(node["value"]) if "value" in node else None,
        )
    if isinstance(node, str):
        return (None, node)
    return (None, None)


def parse_lldpcli_chassis(raw: Any) -> dict[str, Any]:
    """Normalize `lldpcli -f json show chassis details` output."""
    if not isinstance(raw, dict):
        return {}
    local = raw.get("local-chassis", raw)
    chassis_block = local.get("chassis", {}) if isinstance(local, dict) else {}
    if isinstance(chassis_block, dict) and len(chassis_block) == 1:
        only_key = next(iter(chassis_block))
        entry = chassis_block[only_key]
        if isinstance(entry, dict):
            id_type, id_val = _extract_id(entry.get("id"))
            return {
                "system_name": only_key,
                "chassis_id_type": id_type,
                "chassis_id": id_val,
                "system_description": entry.get("descr"),
            }
    return {}


def parse_lldpcli_neighbors(raw: Any) -> list[dict[str, Any]]:
    """Normalize `lldpcli -f json show neighbors details` output into a flat neighbor list."""
    if not isinstance(raw, dict):
        return []
    lldp = raw.get("lldp", raw)
    if not isinstance(lldp, dict):
        return []
    interfaces = lldp.get("interface")
    neighbors: list[dict[str, Any]] = []
    for item in _as_list(interfaces):
        if not isinstance(item, dict):
            continue
        for iface_name, iface_body in item.items():
            if not isinstance(iface_body, dict):
                continue
            via = iface_body.get("via")
            age = iface_body.get("age")
            chassis_dict = iface_body.get("chassis", {})
            sys_name = None
            chassis_id_type = None
            chassis_id = None
            sys_descr = None
            if isinstance(chassis_dict, dict):
                if "id" in chassis_dict and isinstance(chassis_dict["id"], dict):
                    # IEEE 802.1AB allows neighbors to omit optional System Name (TLV 5);
                    # lldpcli then emits the chassis object directly without a name wrapper.
                    chassis_id_type, chassis_id = _extract_id(chassis_dict.get("id"))
                    sys_descr = chassis_dict.get("descr")
                else:
                    for cname, cbody in chassis_dict.items():
                        sys_name = cname
                        if isinstance(cbody, dict):
                            chassis_id_type, chassis_id = _extract_id(cbody.get("id"))
                            sys_descr = cbody.get("descr")
                        break
            port_dict = iface_body.get("port", {})
            port_id_type = None
            port_id = None
            port_descr = None
            ttl = None
            if isinstance(port_dict, dict):
                port_id_type, port_id = _extract_id(port_dict.get("id"))
                port_descr = port_dict.get("descr")
                raw_ttl = port_dict.get("ttl")
                if raw_ttl is not None:
                    try:
                        ttl = int(str(raw_ttl))
                    except ValueError:
                        ttl = None
            neighbors.append(
                {
                    "interface": iface_name,
                    "via": via,
                    "age": age,
                    "system_name": sys_name,
                    "chassis_id_type": chassis_id_type,
                    "chassis_id": chassis_id,
                    "system_description": sys_descr,
                    "port_id_type": port_id_type,
                    "port_id": port_id,
                    "port_description": port_descr,
                    "ttl": ttl,
                }
            )
    return neighbors
