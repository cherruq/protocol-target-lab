"""RFC 1058 RIPv1 & RFC 2453 RIPv2 wire codec, config validation, and BIRD 2 helpers."""

from __future__ import annotations

import hashlib
import ipaddress
import json
import re
import socket
import struct
from typing import Any

RIP_PORT = 520
RIP_MULTICAST_GROUP = "224.0.0.9"
BIRD_VERSION = "2.20.1"

CMD_REQUEST = 1
CMD_RESPONSE = 2
COMMAND_NAMES = {
    CMD_REQUEST: "REQUEST",
    CMD_RESPONSE: "RESPONSE",
}

AFI_UNSPEC = 0
AFI_IPV4 = 2
AFI_AUTH = 0xFFFF
AUTH_TYPE_PLAINTEXT = 2

RIP_HEADER_LEN = 4
RIP_RTE_LEN = 20
RIP_MAX_RTES_PER_PACKET = 25
RIP_INFINITY = 16

ETH_P_IP = 0x0800
IP_PROTO_UDP = 17

MIN_UPDATE_TIME = 2
MAX_UPDATE_TIME = 60
MIN_TIMEOUT_TIME = 10
MAX_TIMEOUT_TIME = 300
MIN_ADVERTISED_ROUTES = 1
MAX_ADVERTISED_ROUTES = 8

RFC1918_NETS = (
    ipaddress.IPv4Network("10.0.0.0/8"),
    ipaddress.IPv4Network("172.16.0.0/12"),
    ipaddress.IPv4Network("192.168.0.0/16"),
)
LINK_LOCAL_NET = ipaddress.IPv4Network("169.254.0.0/16")

AUTH_MODES = ("none", "plaintext")
AUTH_PASSWORD_RE = re.compile(r"^[!-~]{1,16}$")
FORBIDDEN_PASSWORD_CHARS = ('"', "\\", ";")

COMMON_CONFIG_KEYS = {
    "subnet_cidr",
    "router_ip",
    "peer_ip",
    "router_id",
    "update_time",
    "timeout_time",
    "advertised_routes",
}
V2_EXTRA_CONFIG_KEYS = {
    "auth_mode",
    "auth_password",
}


class RipConfigError(ValueError):
    """Raised when RIP configuration fails strict validation."""


class RipWireError(ValueError):
    """Raised when a RIP UDP datagram or Ethernet frame is malformed."""


def subnet_gateway_ip(network: ipaddress.IPv4Network) -> ipaddress.IPv4Address:
    return ipaddress.IPv4Address(int(network.network_address) + 1)


def is_rfc1918_subnet(network: ipaddress.IPv4Network) -> bool:
    return any(network.subnet_of(parent) for parent in RFC1918_NETS)


def classful_prefixlen(addr: ipaddress.IPv4Address) -> int | None:
    first = int(addr) >> 24
    if 1 <= first <= 126:
        return 8
    if 128 <= first <= 191:
        return 16
    if 192 <= first <= 223:
        return 24
    return None


def _is_routable_unicast_network(net: ipaddress.IPv4Network) -> bool:
    first = int(net.network_address) >> 24
    if first == 0 or first == 127 or first >= 224:
        return False
    if net.overlaps(LINK_LOCAL_NET):
        return False
    return True


def _parse_int(value: Any, name: str) -> int:
    if isinstance(value, bool) or not isinstance(value, int):
        raise RipConfigError(f"config.{name}: must be an integer")
    return value


def _parse_str(value: Any, name: str) -> str:
    if not isinstance(value, str):
        raise RipConfigError(f"config.{name}: must be a string")
    return value


def _parse_ipv4(value: Any, name: str) -> ipaddress.IPv4Address:
    text = _parse_str(value, name)
    if text != text.strip() or not text:
        raise RipConfigError(f"config.{name}: must be a valid IPv4 address")
    try:
        return ipaddress.IPv4Address(text)
    except ipaddress.AddressValueError as exc:
        raise RipConfigError(f"config.{name}: invalid IPv4 address") from exc


def validate_config(raw: Any, rip_version: int) -> dict[str, Any]:
    if rip_version not in (1, 2):
        raise RipConfigError(f"unsupported RIP version: {rip_version}")
    if not isinstance(raw, dict):
        raise RipConfigError("config must be a JSON object")

    allowed_keys = (
        COMMON_CONFIG_KEYS | V2_EXTRA_CONFIG_KEYS
        if rip_version == 2
        else COMMON_CONFIG_KEYS
    )
    unknown = sorted(set(raw.keys()) - allowed_keys)
    if unknown:
        raise RipConfigError(f"unknown config fields: {', '.join(unknown)}")
    missing = sorted(allowed_keys - set(raw.keys()))
    if missing:
        raise RipConfigError(f"missing config fields: {', '.join(missing)}")

    subnet_raw = _parse_str(raw["subnet_cidr"], "subnet_cidr")
    if subnet_raw != subnet_raw.strip() or subnet_raw.count("/") != 1:
        raise RipConfigError("config.subnet_cidr: must be CIDR notation (e.g. 10.240.51.0/24)")
    sub_addr_str, sub_prefix_str = subnet_raw.split("/", 1)
    try:
        subnet = ipaddress.IPv4Network(subnet_raw, strict=True)
    except (ipaddress.AddressValueError, ipaddress.NetmaskValueError, ValueError) as exc:
        raise RipConfigError(f"config.subnet_cidr: {exc}") from exc
    if sub_prefix_str != str(subnet.prefixlen) or sub_addr_str != str(subnet.network_address):
        raise RipConfigError(
            "config.subnet_cidr: must use canonical IPv4 CIDR notation without leading zeros or signs"
        )
    if not (24 <= subnet.prefixlen <= 28):
        raise RipConfigError("config.subnet_cidr: prefix length must be between /24 and /28")
    if not is_rfc1918_subnet(subnet):
        raise RipConfigError("config.subnet_cidr: must lie inside RFC 1918 private space")

    gateway = subnet_gateway_ip(subnet)
    router_ip = _parse_ipv4(raw["router_ip"], "router_ip")
    peer_ip = _parse_ipv4(raw["peer_ip"], "peer_ip")
    router_id = _parse_ipv4(raw["router_id"], "router_id")

    for field_name, ip_val in (("router_ip", router_ip), ("peer_ip", peer_ip)):
        if ip_val not in subnet or ip_val in (subnet.network_address, subnet.broadcast_address):
            raise RipConfigError(f"config.{field_name}: must be a usable host inside {subnet}")
        if ip_val == gateway:
            raise RipConfigError(
                f"config.{field_name}: cannot equal reserved bridge gateway {gateway}"
            )
    if router_ip == peer_ip:
        raise RipConfigError("config.peer_ip: must differ from router_ip")

    if (
        router_id == ipaddress.IPv4Address("0.0.0.0")
        or router_id == ipaddress.IPv4Address("255.255.255.255")
        or router_id.is_multicast
        or router_id.is_loopback
    ):
        raise RipConfigError(
            "config.router_id: must be a non-zero unicast IPv4 router identifier"
        )

    update_time = _parse_int(raw["update_time"], "update_time")
    if not (MIN_UPDATE_TIME <= update_time <= MAX_UPDATE_TIME):
        raise RipConfigError(
            f"config.update_time: must be between {MIN_UPDATE_TIME} and {MAX_UPDATE_TIME} seconds"
        )

    timeout_time = _parse_int(raw["timeout_time"], "timeout_time")
    if not (MIN_TIMEOUT_TIME <= timeout_time <= MAX_TIMEOUT_TIME):
        raise RipConfigError(
            f"config.timeout_time: must be between {MIN_TIMEOUT_TIME} and {MAX_TIMEOUT_TIME} seconds"
        )
    if timeout_time < update_time * 3:
        raise RipConfigError("config.timeout_time: must be at least update_time * 3")

    routes_raw = raw["advertised_routes"]
    if not isinstance(routes_raw, list):
        raise RipConfigError("config.advertised_routes: must be an array of IPv4 CIDRs")
    if not (MIN_ADVERTISED_ROUTES <= len(routes_raw) <= MAX_ADVERTISED_ROUTES):
        raise RipConfigError(
            f"config.advertised_routes: must contain {MIN_ADVERTISED_ROUTES}..{MAX_ADVERTISED_ROUTES} prefixes"
        )

    normalized_routes: list[str] = []
    seen_routes: set[str] = set()
    for idx, item in enumerate(routes_raw):
        if not isinstance(item, str) or item != item.strip() or item.count("/") != 1:
            raise RipConfigError(
                f"config.advertised_routes[{idx}]: must be a strict IPv4 CIDR string"
            )
        addr_str, prefix_str = item.split("/", 1)
        try:
            net = ipaddress.IPv4Network(item, strict=True)
        except (ipaddress.AddressValueError, ipaddress.NetmaskValueError, ValueError) as exc:
            raise RipConfigError(f"config.advertised_routes[{idx}]: {exc}") from exc
        if prefix_str != str(net.prefixlen) or addr_str != str(net.network_address):
            raise RipConfigError(
                f"config.advertised_routes[{idx}]: must use canonical IPv4 CIDR notation without leading zeros or signs"
            )
        if not _is_routable_unicast_network(net):
            raise RipConfigError(
                f"config.advertised_routes[{idx}]: must be a routable unicast IPv4 network"
            )
        if net.overlaps(subnet):
            raise RipConfigError(
                f"config.advertised_routes[{idx}]: must not overlap data subnet {subnet}"
            )
        if rip_version == 1:
            expected_len = classful_prefixlen(net.network_address)
            if expected_len is None or net.prefixlen != expected_len:
                raise RipConfigError(
                    f"config.advertised_routes[{idx}]: RIPv1 requires a classful IPv4 prefix "
                    f"(Class A /8, Class B /16, or Class C /24), got {net}"
                )
        else:
            if not (8 <= net.prefixlen <= 30):
                raise RipConfigError(
                    f"config.advertised_routes[{idx}]: RIPv2 prefix length must be /8../30"
                )
        canonical = str(net)
        if canonical in seen_routes:
            raise RipConfigError(
                f"config.advertised_routes[{idx}]: duplicate prefix {canonical}"
            )
        seen_routes.add(canonical)
        normalized_routes.append(canonical)

    result: dict[str, Any] = {
        "subnet_cidr": str(subnet),
        "router_ip": str(router_ip),
        "peer_ip": str(peer_ip),
        "router_id": str(router_id),
        "update_time": update_time,
        "timeout_time": timeout_time,
        "advertised_routes": normalized_routes,
    }

    if rip_version == 2:
        auth_mode = _parse_str(raw["auth_mode"], "auth_mode")
        if auth_mode not in AUTH_MODES:
            raise RipConfigError("config.auth_mode: must be 'none' or 'plaintext'")
        auth_password = _parse_str(raw["auth_password"], "auth_password")
        if not AUTH_PASSWORD_RE.fullmatch(auth_password) or any(
            ch in auth_password for ch in FORBIDDEN_PASSWORD_CHARS
        ):
            raise RipConfigError(
                "config.auth_password: must be 1..16 printable ASCII characters without whitespace, quotes, backslash, or semicolon"
            )
        result["auth_mode"] = auth_mode
        result["auth_password"] = auth_password

    return result


def config_sha256(config: dict[str, Any], rip_version: int) -> str:
    validated = validate_config(config, rip_version)
    canonical = json.dumps(validated, sort_keys=True, separators=(",", ":")).encode("utf-8")
    return hashlib.sha256(canonical).hexdigest()


def render_bird_conf(config: dict[str, Any], rip_version: int, data_iface: str) -> str:
    """Render a minimal, kernel-isolated bird.conf for RIPv1 or RIPv2."""
    if not re.fullmatch(r"[A-Za-z0-9_.:-]{1,15}", data_iface):
        raise RipConfigError(f"invalid interface name for bird.conf: {data_iface!r}")

    garbage_time = max(10, min(60, config["timeout_time"] // 2))
    static_lines = "\n".join(
        f"    route {prefix} blackhole;" for prefix in config["advertised_routes"]
    )

    if rip_version == 1:
        # WORKAROUND (do not remove or change to `check zero on`):
        # In BIRD 2.x (lib/ip.h), `ipa_from_ip4(0)` produces `::ffff:0.0.0.0`,
        # for which `ipa_nonzero()` evaluates to true; with `check zero on`,
        # BIRD 2.20.1 rejects every valid RIPv1 RTE (`next_hop=0.0.0.0`) as
        # "RIPv1 reserved field is nonzero". Setting `check zero off` lets
        # unmodified upstream BIRD 2.20.1 learn RFC 1058 RIPv1 routes cleanly
        # while still normalizing tag=0, next_hop=IPA_NONE, and classful mask.
        iface_opts = [
            "        version 1;",
            "        version only on;",
            "        mode broadcast;",
            f"        update time {config['update_time']};",
            f"        timeout time {config['timeout_time']};",
            f"        garbage time {garbage_time};",
            "        check zero off;",
        ]
    else:
        iface_opts = [
            "        version 2;",
            "        version only on;",
            "        mode multicast;",
            f"        update time {config['update_time']};",
            f"        timeout time {config['timeout_time']};",
            f"        garbage time {garbage_time};",
        ]
        if config.get("auth_mode") == "plaintext":
            pwd = config["auth_password"]
            iface_opts.append("        authentication plaintext;")
            iface_opts.append(f'        password "{pwd}";')
        else:
            iface_opts.append("        authentication none;")

    iface_block = "\n".join(iface_opts)
    # Intentionally omit `protocol kernel` so BIRD never mutates kernel routing tables.
    return (
        "log stderr { warning, error, fatal, bug, remote, auth };\n"
        f"router id {config['router_id']};\n\n"
        "protocol device {\n"
        "    scan time 5;\n"
        "}\n\n"
        "protocol static rip_static {\n"
        "    ipv4;\n"
        f"{static_lines}\n"
        "}\n\n"
        "protocol rip rip_lab {\n"
        "    ipv4 {\n"
        "        import all;\n"
        '        export where proto = "rip_static";\n'
        "    };\n"
        f'    interface "{data_iface}" {{\n'
        f"{iface_block}\n"
        "    };\n"
        "}\n"
    )


def query_bird_ctl(ctl_path: str, command: str, timeout: float = 2.0) -> list[str]:
    """Send a single CLI command to BIRD's Unix control socket and return body lines."""
    sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    sock.settimeout(timeout)
    try:
        sock.connect(ctl_path)
        reader = sock.makefile("rwb", buffering=0)
        try:
            banner = reader.readline()
            if not banner:
                raise RuntimeError("BIRD control socket closed before greeting")
            reader.write((command.strip() + "\n").encode("ascii"))
            lines: list[str] = []
            while True:
                raw = reader.readline()
                if not raw:
                    break
                line = raw.decode("utf-8", errors="replace").rstrip("\r\n")
                if line.startswith("+"):
                    continue
                if line.startswith(" "):
                    lines.append(line[1:])
                elif len(line) >= 5 and line[:4].isdigit() and line[4] in (" ", "-"):
                    code = int(line[:4])
                    if code >= 8000:
                        raise RuntimeError(f"BIRD control error {code}: {line[5:]}")
                    if code != 0:
                        lines.append(line[5:])
                    if line[4] == " ":
                        break
            return lines
        finally:
            reader.close()
    finally:
        sock.close()


_ROUTE_HEAD_RE = re.compile(
    r"^(?P<prefix>\d+\.\d+\.\d+\.\d+/\d+)\s+"
    r"(?P<kind>\S+)\s+"
    r"\[(?P<proto>[A-Za-z0-9_.-]+)\s+(?P<since>[^\]]+)\]\s*"
    r"(?P<best>\*?)\s*"
    r"\((?P<pref>\d+)(?:/(?P<metric>\d+))?\)"
)
_ROUTE_CONT_RE = re.compile(
    r"^\s+(?P<kind>\S+)\s+"
    r"\[(?P<proto>[A-Za-z0-9_.-]+)\s+(?P<since>[^\]]+)\]\s*"
    r"(?P<best>\*?)\s*"
    r"\((?P<pref>\d+)(?:/(?P<metric>\d+))?\)"
)
_ROUTE_VIA_RE = re.compile(r"^\s*via\s+(?P<next_hop>\d+\.\d+\.\d+\.\d+)\s+on\s+(?P<iface>\S+)")


def _make_route_entry(prefix: str, m: re.Match[str]) -> dict[str, Any]:
    proto = m.group("proto")
    metric_str = m.group("metric")
    source = "static" if proto == "rip_static" else ("rip" if proto == "rip_lab" else proto)
    return {
        "prefix": prefix,
        "source": source,
        "protocol": proto,
        "route_type": m.group("kind"),
        "preference": int(m.group("pref")),
        "metric": int(metric_str) if metric_str is not None else 1,
        "next_hop": None,
        "interface": None,
        "since": m.group("since"),
    }


def parse_bird_routes(lines: list[str]) -> list[dict[str, Any]]:
    """Parse BIRD `show route` output (including multi-path same-prefix routes)."""
    routes: list[dict[str, Any]] = []
    last_prefix: str | None = None
    current: dict[str, Any] | None = None
    for line in lines:
        m = _ROUTE_HEAD_RE.match(line)
        if m:
            last_prefix = m.group("prefix")
            current = _make_route_entry(last_prefix, m)
            routes.append(current)
            continue
        if last_prefix is not None:
            cm = _ROUTE_CONT_RE.match(line)
            if cm:
                current = _make_route_entry(last_prefix, cm)
                routes.append(current)
                continue
        if current is not None:
            via = _ROUTE_VIA_RE.match(line)
            if via:
                current["next_hop"] = via.group("next_hop")
                current["interface"] = via.group("iface")
    return routes


def parse_bird_protocols(lines: list[str]) -> dict[str, dict[str, str]]:
    """Parse BIRD `show protocols` table keyed by protocol name."""
    result: dict[str, dict[str, str]] = {}
    for line in lines:
        cols = line.split()
        if len(cols) < 5 or cols[0] == "Name":
            continue
        result[cols[0]] = {
            "proto": cols[1],
            "table": cols[2],
            "state": cols[3],
            "since": cols[4],
            "info": " ".join(cols[5:]) if len(cols) > 5 else "",
        }
    return result


def parse_bird_rip_neighbors(lines: list[str]) -> list[dict[str, Any]]:
    """Parse BIRD `show rip neighbors` output."""
    neighbors: list[dict[str, Any]] = []
    for line in lines:
        cols = line.split()
        if len(cols) < 5 or cols[0] in ("IP", "rip_lab:"):
            continue
        try:
            ipaddress.IPv4Address(cols[0])
            metric = int(cols[2])
            routes = int(cols[3])
        except (ipaddress.AddressValueError, ValueError):
            continue
        neighbors.append(
            {
                "ip": cols[0],
                "interface": cols[1],
                "metric": metric,
                "routes": routes,
                "seen": cols[4],
            }
        )
    return neighbors


def _encode_auth_rte(password: str) -> bytes:
    raw = password.encode("ascii")
    if len(raw) > 16:
        raise RipWireError("RIPv2 plaintext password exceeds 16 bytes")
    padded = raw + b"\x00" * (16 - len(raw))
    return struct.pack("!HH", AFI_AUTH, AUTH_TYPE_PLAINTEXT) + padded


def encode_rip_request(
    version: int,
    *,
    auth_password: str | None = None,
) -> bytes:
    """Encode a full-table RIP Request (Command=1, AFI=0, metric=16)."""
    if version not in (1, 2):
        raise RipWireError(f"unsupported RIP version: {version}")
    parts = [struct.pack("!BBH", CMD_REQUEST, version, 0)]
    if version == 2 and auth_password is not None:
        parts.append(_encode_auth_rte(auth_password))
    parts.append(struct.pack("!HH4s4s4sI", AFI_UNSPEC, 0, b"\x00" * 4, b"\x00" * 4, b"\x00" * 4, RIP_INFINITY))
    return b"".join(parts)


def encode_rip_response(
    version: int,
    routes: list[dict[str, Any]],
    *,
    auth_password: str | None = None,
) -> bytes:
    """Encode a RIP Response (Command=2) with 1..25 RTEs (plus optional v2 plaintext auth)."""
    if version not in (1, 2):
        raise RipWireError(f"unsupported RIP version: {version}")
    if not routes:
        raise RipWireError("RIP response requires at least one route entry")
    max_routes = RIP_MAX_RTES_PER_PACKET - (1 if (version == 2 and auth_password is not None) else 0)
    if len(routes) > max_routes:
        raise RipWireError(f"too many RTEs ({len(routes)} > {max_routes})")

    parts = [struct.pack("!BBH", CMD_RESPONSE, version, 0)]
    if version == 2 and auth_password is not None:
        parts.append(_encode_auth_rte(auth_password))

    for entry in routes:
        net = ipaddress.IPv4Network(entry["prefix"], strict=True)
        metric = int(entry.get("metric", 1))
        if not (1 <= metric <= RIP_INFINITY):
            raise RipWireError(f"invalid RIP metric: {metric}")
        if version == 1:
            tag = 0
            mask_bytes = b"\x00\x00\x00\x00"
            nh_bytes = b"\x00\x00\x00\x00"
        else:
            tag = int(entry.get("tag", 0)) & 0xFFFF
            mask_bytes = net.netmask.packed
            nh_str = entry.get("next_hop") or "0.0.0.0"
            nh_bytes = ipaddress.IPv4Address(nh_str).packed
        parts.append(
            struct.pack(
                "!HH4s4s4sI",
                AFI_IPV4,
                tag,
                net.network_address.packed,
                mask_bytes,
                nh_bytes,
                metric,
            )
        )
    return b"".join(parts)


def decode_rip_packet(payload: bytes) -> dict[str, Any]:
    """Decode a RIPv1/RIPv2 UDP payload without exposing plaintext passwords."""
    if len(payload) < RIP_HEADER_LEN:
        raise RipWireError(f"RIP packet too short ({len(payload)} bytes)")
    command, version, must_be_zero = struct.unpack("!BBH", payload[:RIP_HEADER_LEN])
    if command not in COMMAND_NAMES:
        raise RipWireError(f"unknown RIP command {command}")
    if version not in (1, 2):
        raise RipWireError(f"unsupported RIP version {version}")
    if must_be_zero != 0:
        raise RipWireError(f"non-zero RIP header reserved field 0x{must_be_zero:04x}")
    body = payload[RIP_HEADER_LEN:]
    if len(body) == 0 or (len(body) % RIP_RTE_LEN) != 0:
        raise RipWireError(f"invalid RIP RTE body length {len(body)}")

    auth_present = False
    auth_type: str | None = None
    entries: list[dict[str, Any]] = []
    offset = 0
    while offset < len(body):
        chunk = body[offset : offset + RIP_RTE_LEN]
        offset += RIP_RTE_LEN
        afi, tag, addr_b, mask_b, nh_b, metric = struct.unpack("!HH4s4s4sI", chunk)
        if afi == AFI_AUTH:
            if version != 2:
                raise RipWireError("authentication RTE is invalid in RIPv1")
            if offset != RIP_RTE_LEN:
                raise RipWireError("authentication RTE must be the first entry")
            auth_present = True
            auth_type = "plaintext" if tag == AUTH_TYPE_PLAINTEXT else f"type-{tag}"
            # Never store or return raw plaintext password bytes!
            continue
        if afi == AFI_UNSPEC:
            if command != CMD_REQUEST:
                raise RipWireError("AFI=0 route entry is only valid in RIP Request")
            entries.append(
                {
                    "afi": AFI_UNSPEC,
                    "prefix": "0.0.0.0/0",
                    "netmask": "0.0.0.0",
                    "next_hop": "0.0.0.0",
                    "tag": tag,
                    "metric": metric,
                    "table_request": metric == RIP_INFINITY,
                }
            )
            continue
        if afi != AFI_IPV4:
            raise RipWireError(f"unsupported RIP AFI {afi}")
        addr = ipaddress.IPv4Address(addr_b)
        mask = ipaddress.IPv4Address(mask_b)
        nh = ipaddress.IPv4Address(nh_b)
        if not (0 <= metric <= RIP_INFINITY):
            raise RipWireError(f"RIP metric out of range: {metric}")
        if version == 1:
            if tag != 0 or int(mask) != 0 or int(nh) != 0:
                raise RipWireError("RIPv1 reserved RTE field is non-zero")
            pxlen = classful_prefixlen(addr)
            if pxlen is None:
                prefix_str = f"{addr}/32"
            else:
                net = ipaddress.IPv4Network(f"{addr}/{pxlen}", strict=False)
                prefix_str = str(net)
            mask_str = "0.0.0.0"
        else:
            try:
                net = ipaddress.IPv4Network((addr, str(mask)), strict=False)
            except ValueError as exc:
                raise RipWireError(f"invalid RIPv2 netmask {mask}") from exc
            prefix_str = str(net)
            mask_str = str(mask)
        entries.append(
            {
                "afi": AFI_IPV4,
                "prefix": prefix_str,
                "netmask": mask_str,
                "next_hop": str(nh),
                "tag": tag,
                "metric": metric,
            }
        )

    return {
        "command": command,
        "command_name": COMMAND_NAMES[command],
        "version": version,
        "auth_present": auth_present,
        "auth_type": auth_type,
        "entries": entries,
    }


def decode_rip_ethernet_frame(frame: bytes) -> dict[str, Any] | None:
    """Decode an Ethernet/IPv4/UDP/520 frame for passive AF_PACKET observation.

    Returns None for non-IPv4 or non-UDP-520 frames; raises RipWireError if a
    UDP 520 datagram is malformed.
    """
    if len(frame) < 14:
        return None
    ethertype = struct.unpack("!H", frame[12:14])[0]
    offset = 14
    if ethertype == 0x8100:
        if len(frame) < 18:
            return None
        ethertype = struct.unpack("!H", frame[16:18])[0]
        offset = 18
    if ethertype != ETH_P_IP:
        return None
    if len(frame) < offset + 20:
        return None
    ver_ihl = frame[offset]
    if (ver_ihl >> 4) != 4:
        return None
    ihl = (ver_ihl & 0x0F) * 4
    if ihl < 20 or len(frame) < offset + ihl:
        return None
    total_len = struct.unpack("!H", frame[offset + 2 : offset + 4])[0]
    if total_len < ihl or len(frame) < offset + total_len:
        return None
    proto = frame[offset + 9]
    if proto != IP_PROTO_UDP:
        return None
    src_ip = str(ipaddress.IPv4Address(frame[offset + 12 : offset + 16]))
    dst_ip = str(ipaddress.IPv4Address(frame[offset + 16 : offset + 20]))
    udp_off = offset + ihl
    if offset + total_len < udp_off + 8:
        return None
    src_port, dst_port, udp_len, _ = struct.unpack("!HHHH", frame[udp_off : udp_off + 8])
    if src_port != RIP_PORT and dst_port != RIP_PORT:
        return None
    if udp_len < 8 or udp_off + udp_len > offset + total_len:
        raise RipWireError(f"truncated UDP/520 datagram (udp_len={udp_len})")
    rip_payload = frame[udp_off + 8 : udp_off + udp_len]
    decoded = decode_rip_packet(rip_payload)
    decoded["src_ip"] = src_ip
    decoded["dst_ip"] = dst_ip
    decoded["src_port"] = src_port
    decoded["dst_port"] = dst_port
    return decoded
