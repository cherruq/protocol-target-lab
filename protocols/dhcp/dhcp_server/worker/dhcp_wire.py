#!/usr/bin/env python3
"""Pure-Python RFC 2131 / RFC 2132 DHCPv4 wire codec, config validator, and dnsmasq helpers."""

from __future__ import annotations

import hashlib
import ipaddress
import json
import re
import socket
import struct
import time
from typing import Any

DHCP_SERVER_PORT = 67
DHCP_CLIENT_PORT = 68
DHCP_MAGIC_COOKIE = b"\x63\x82\x53\x63"
ETH_P_IP = 0x0800
IPPROTO_UDP = 17
BROADCAST_MAC = "ff:ff:ff:ff:ff:ff"
BROADCAST_IP = "255.255.255.255"
ZERO_IP = "0.0.0.0"

BOOTREQUEST = 1
BOOTREPLY = 2
HTYPE_ETHERNET = 1
HLEN_ETHERNET = 6
FLAG_BROADCAST = 0x8000

MSG_DISCOVER = 1
MSG_OFFER = 2
MSG_REQUEST = 3
MSG_DECLINE = 4
MSG_ACK = 5
MSG_NAK = 6
MSG_RELEASE = 7
MSG_INFORM = 8

MESSAGE_TYPE_NAMES: dict[int, str] = {
    MSG_DISCOVER: "DISCOVER",
    MSG_OFFER: "OFFER",
    MSG_REQUEST: "REQUEST",
    MSG_DECLINE: "DECLINE",
    MSG_ACK: "ACK",
    MSG_NAK: "NAK",
    MSG_RELEASE: "RELEASE",
    MSG_INFORM: "INFORM",
}

MESSAGE_TYPE_COUNTER_KEYS: dict[int, str] = {
    MSG_DISCOVER: "discover",
    MSG_OFFER: "offer",
    MSG_REQUEST: "request",
    MSG_DECLINE: "decline",
    MSG_ACK: "ack",
    MSG_NAK: "nak",
    MSG_RELEASE: "release",
    MSG_INFORM: "inform",
}

OPT_PAD = 0
OPT_SUBNET_MASK = 1
OPT_ROUTER = 3
OPT_DNS_SERVER = 6
OPT_HOSTNAME = 12
OPT_DOMAIN_NAME = 15
OPT_REQUESTED_IP = 50
OPT_LEASE_TIME = 51
OPT_MESSAGE_TYPE = 53
OPT_SERVER_ID = 54
OPT_PARAM_REQ_LIST = 55
OPT_MESSAGE = 56
OPT_RENEWAL_TIME = 58
OPT_REBINDING_TIME = 59
OPT_CLIENT_ID = 61
OPT_END = 255

MIN_LEASE_SECONDS = 120
MAX_LEASE_SECONDS = 86400
MAX_POOL_SIZE = 200

MAC_RE = re.compile(r"^[0-9a-fA-F]{2}(:[0-9a-fA-F]{2}){5}$")
DOMAIN_LABEL_RE = re.compile(r"^[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?$")

RFC1918_NETWORKS = (
    ipaddress.IPv4Network("10.0.0.0/8"),
    ipaddress.IPv4Network("172.16.0.0/12"),
    ipaddress.IPv4Network("192.168.0.0/16"),
)

EXPECTED_CONFIG_FIELDS = {
    "subnet_cidr",
    "server_ip",
    "pool_start",
    "pool_end",
    "lease_seconds",
    "router_ip",
    "dns_server_ip",
    "domain_name",
    "authoritative",
    "test_peer_mac",
}


class DhcpConfigError(ValueError):
    """Raised when DHCP server configuration fails strict validation."""


class DhcpWireError(ValueError):
    """Raised when a DHCPv4 frame or packet violates RFC 2131 / RFC 2132 structure."""


def normalize_mac(value: str) -> str:
    if not isinstance(value, str) or not MAC_RE.fullmatch(value):
        raise DhcpConfigError(f"invalid MAC address: {value!r}")
    parts = [int(p, 16) for p in value.split(":")]
    if (parts[0] & 1) != 0 or all(p == 0 for p in parts):
        raise DhcpConfigError(f"non-zero unicast MAC required: {value!r}")
    return value.lower()


def mac_to_bytes(mac: str) -> bytes:
    if not isinstance(mac, str) or not MAC_RE.fullmatch(mac):
        raise DhcpWireError(f"invalid MAC: {mac!r}")
    return bytes(int(p, 16) for p in mac.split(":"))


def bytes_to_mac(raw: bytes) -> str:
    if len(raw) != 6:
        raise DhcpWireError(f"MAC must be 6 bytes, got {len(raw)}")
    return ":".join(f"{b:02x}" for b in raw)


def parse_canonical_ipv4(value: Any, field: str) -> ipaddress.IPv4Address:
    if not isinstance(value, str):
        raise DhcpConfigError(f"{field}: IPv4 address string required")
    try:
        addr = ipaddress.IPv4Address(value)
    except ValueError as exc:
        raise DhcpConfigError(f"{field}: invalid IPv4 address {value!r}") from exc
    if str(addr) != value:
        raise DhcpConfigError(f"{field}: canonical IPv4 format required ({addr})")
    return addr


def validate_unicast_ipv4(value: Any, field: str) -> str:
    addr = parse_canonical_ipv4(value, field)
    if (
        addr.is_unspecified
        or addr.is_loopback
        or addr.is_multicast
        or addr.is_link_local
        or addr.is_reserved
        or str(addr) == BROADCAST_IP
    ):
        raise DhcpConfigError(f"{field}: unicast IPv4 address required, got {value!r}")
    return str(addr)


def parse_subnet_cidr(value: Any) -> ipaddress.IPv4Network:
    if not isinstance(value, str) or "/" not in value:
        raise DhcpConfigError("subnet_cidr: canonical RFC 1918 IPv4 /24../28 CIDR required")
    try:
        net = ipaddress.IPv4Network(value, strict=True)
    except ValueError as exc:
        raise DhcpConfigError(f"subnet_cidr: invalid network CIDR {value!r}") from exc
    if str(net) != value:
        raise DhcpConfigError(f"subnet_cidr: canonical CIDR format required ({net})")
    if not (24 <= net.prefixlen <= 28):
        raise DhcpConfigError(f"subnet_cidr: prefix length must be between /24 and /28, got /{net.prefixlen}")
    if not any(net.subnet_of(private) for private in RFC1918_NETWORKS):
        raise DhcpConfigError("subnet_cidr: must lie inside RFC 1918 private space (10/8, 172.16/12, 192.168/16)")
    return net


def subnet_gateway_ip(network: ipaddress.IPv4Network) -> ipaddress.IPv4Address:
    return network.network_address + 1


def validate_domain_name(value: Any) -> str:
    if not isinstance(value, str):
        raise DhcpConfigError("domain_name: string required")
    if value == "":
        return ""
    if len(value) > 128 or value.strip() != value:
        raise DhcpConfigError("domain_name: empty or 1..128 ASCII DNS domain required")
    labels = value.split(".")
    if any(not DOMAIN_LABEL_RE.fullmatch(label) for label in labels):
        raise DhcpConfigError(f"domain_name: invalid DNS domain syntax {value!r}")
    return value


def validate_config(raw: Any) -> dict[str, Any]:
    if not isinstance(raw, dict):
        raise DhcpConfigError("config must be a JSON object")
    keys = set(raw.keys())
    unknown = sorted(keys - EXPECTED_CONFIG_FIELDS)
    if unknown:
        raise DhcpConfigError(f"unknown config field(s): {', '.join(unknown)}")
    missing = sorted(EXPECTED_CONFIG_FIELDS - keys)
    if missing:
        raise DhcpConfigError(f"missing config field(s): {', '.join(missing)}")

    network = parse_subnet_cidr(raw["subnet_cidr"])
    gw = subnet_gateway_ip(network)
    net_addr = network.network_address
    bcast = network.broadcast_address

    server_ip = parse_canonical_ipv4(raw["server_ip"], "server_ip")
    if not (net_addr < server_ip < bcast) or server_ip == gw:
        raise DhcpConfigError(
            f"server_ip: must be a usable host inside {network} other than gateway {gw}"
        )

    pool_start = parse_canonical_ipv4(raw["pool_start"], "pool_start")
    pool_end = parse_canonical_ipv4(raw["pool_end"], "pool_end")
    if not (net_addr < pool_start < bcast) or not (net_addr < pool_end < bcast):
        raise DhcpConfigError(f"pool_start/pool_end: must be usable hosts inside {network}")
    if pool_start > pool_end:
        raise DhcpConfigError("pool_start must be <= pool_end")
    if pool_start <= gw <= pool_end:
        raise DhcpConfigError(f"pool range must exclude bridge gateway {gw}")
    if pool_start <= server_ip <= pool_end:
        raise DhcpConfigError(f"pool range must exclude server_ip {server_ip}")
    pool_size = int(pool_end) - int(pool_start) + 1
    if pool_size < 1 or pool_size > MAX_POOL_SIZE:
        raise DhcpConfigError(f"pool size must be 1..{MAX_POOL_SIZE} addresses, got {pool_size}")

    lease_seconds = raw["lease_seconds"]
    if isinstance(lease_seconds, bool) or not isinstance(lease_seconds, int):
        raise DhcpConfigError("lease_seconds: integer required")
    if not (MIN_LEASE_SECONDS <= lease_seconds <= MAX_LEASE_SECONDS):
        raise DhcpConfigError(
            f"lease_seconds: integer {MIN_LEASE_SECONDS}..{MAX_LEASE_SECONDS} required"
        )

    router_raw = raw["router_ip"]
    if not isinstance(router_raw, str):
        raise DhcpConfigError("router_ip: string required")
    router_ip = "" if router_raw == "" else validate_unicast_ipv4(router_raw, "router_ip")

    dns_raw = raw["dns_server_ip"]
    if not isinstance(dns_raw, str):
        raise DhcpConfigError("dns_server_ip: string required")
    dns_server_ip = "" if dns_raw == "" else validate_unicast_ipv4(dns_raw, "dns_server_ip")

    domain_name = validate_domain_name(raw["domain_name"])

    authoritative = raw["authoritative"]
    if not isinstance(authoritative, bool):
        raise DhcpConfigError("authoritative: boolean required")

    test_peer_mac = normalize_mac(raw["test_peer_mac"])

    return {
        "subnet_cidr": str(network),
        "server_ip": str(server_ip),
        "pool_start": str(pool_start),
        "pool_end": str(pool_end),
        "lease_seconds": lease_seconds,
        "router_ip": router_ip,
        "dns_server_ip": dns_server_ip,
        "domain_name": domain_name,
        "authoritative": authoritative,
        "test_peer_mac": test_peer_mac,
    }


def config_sha256(config: dict[str, Any]) -> str:
    canonical = json.dumps(config, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode(
        "utf-8"
    )
    return hashlib.sha256(canonical).hexdigest()


def render_dnsmasq_conf(
    config: dict[str, Any],
    data_iface_name: str,
    lease_file: str,
) -> str:
    validated = validate_config(config)
    if not data_iface_name or any(ch.isspace() or ch in ",;" for ch in data_iface_name):
        raise DhcpConfigError(f"invalid data interface name: {data_iface_name!r}")
    network = ipaddress.IPv4Network(validated["subnet_cidr"], strict=True)
    lines = [
        "# Generated by Protocol Target Lab DHCP Server worker (dnsmasq 2.90)",
        "port=0",
        f"interface={data_iface_name}",
        "bind-interfaces",
        "dhcp-no-override",
        "no-ping",
        f"dhcp-leasefile={lease_file}",
        f"dhcp-range={validated['pool_start']},{validated['pool_end']},{network.netmask},{validated['lease_seconds']}s",
    ]
    if validated["router_ip"]:
        lines.append(f"dhcp-option=option:router,{validated['router_ip']}")
    else:
        # Suppress dnsmasq's automatic Option 3 (router) default when omitted.
        lines.append("dhcp-option=option:router")

    if validated["dns_server_ip"]:
        lines.append(f"dhcp-option=option:dns-server,{validated['dns_server_ip']}")
    else:
        # Suppress dnsmasq's automatic Option 6 (DNS server) default when omitted.
        lines.append("dhcp-option=option:dns-server")

    if validated["domain_name"]:
        lines.append(f"dhcp-option=option:domain-name,{validated['domain_name']}")

    if validated["authoritative"]:
        lines.append("dhcp-authoritative")

    lines.extend(["log-dhcp", "log-facility=-"])
    return "\n".join(lines) + "\n"


def parse_dnsmasq_leases(text: str, now: float | None = None) -> list[dict[str, Any]]:
    current_ts = time.time() if now is None else now
    leases: list[dict[str, Any]] = []
    for raw_line in text.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        parts = line.split()
        if len(parts) < 4:
            continue
        try:
            expiry = int(parts[0])
        except ValueError:
            continue
        mac = parts[1].lower()
        ip_str = parts[2]
        hostname = None if parts[3] == "*" else parts[3]
        client_id = None if len(parts) < 5 or parts[4] == "*" else parts[4]
        remaining = max(0, int(expiry - current_ts)) if expiry > 0 else 0
        leases.append(
            {
                "expiry": expiry,
                "expires_in_seconds": remaining,
                "mac": mac,
                "ip": ip_str,
                "hostname": hostname,
                "client_id": client_id,
            }
        )
    leases.sort(key=lambda item: (item["ip"], item["mac"]))
    return leases


def _ipv4_to_bytes(ip: str) -> bytes:
    try:
        return socket.inet_aton(ip)
    except OSError as exc:
        raise DhcpWireError(f"invalid IPv4 address: {ip!r}") from exc


def _bytes_to_ipv4(raw: bytes) -> str:
    if len(raw) != 4:
        raise DhcpWireError(f"IPv4 address must be 4 bytes, got {len(raw)}")
    return socket.inet_ntoa(raw)


def _internet_checksum(data: bytes) -> int:
    if len(data) % 2 == 1:
        data += b"\x00"
    total = 0
    for idx in range(0, len(data), 2):
        total += (data[idx] << 8) | data[idx + 1]
    while total >> 16:
        total = (total & 0xFFFF) + (total >> 16)
    return (~total) & 0xFFFF


def encode_dhcp_packet(
    *,
    op: int,
    xid: int,
    chaddr: str,
    message_type: int,
    flags: int = FLAG_BROADCAST,
    ciaddr: str = ZERO_IP,
    yiaddr: str = ZERO_IP,
    siaddr: str = ZERO_IP,
    giaddr: str = ZERO_IP,
    server_id: str | None = None,
    requested_ip: str | None = None,
    subnet_mask: str | None = None,
    lease_time: int | None = None,
    routers: list[str] | None = None,
    dns_servers: list[str] | None = None,
    domain_name: str | None = None,
    hostname: str | None = None,
    param_req_list: list[int] | None = None,
    client_id: bytes | None = None,
    extra_options: list[tuple[int, bytes]] | None = None,
    min_length: int = 300,
) -> bytes:
    if op not in (BOOTREQUEST, BOOTREPLY):
        raise DhcpWireError(f"invalid BOOTP op: {op}")
    if message_type not in MESSAGE_TYPE_NAMES:
        raise DhcpWireError(f"invalid DHCP message type: {message_type}")

    mac_raw = mac_to_bytes(chaddr)
    header = struct.pack(
        "!BBBBIHH4s4s4s4s16s64s128s",
        op,
        HTYPE_ETHERNET,
        HLEN_ETHERNET,
        0,
        xid & 0xFFFFFFFF,
        0,
        flags & 0xFFFF,
        _ipv4_to_bytes(ciaddr),
        _ipv4_to_bytes(yiaddr),
        _ipv4_to_bytes(siaddr),
        _ipv4_to_bytes(giaddr),
        mac_raw + b"\x00" * 10,
        b"\x00" * 64,
        b"\x00" * 128,
    )

    opts = bytearray(DHCP_MAGIC_COOKIE)

    def add_opt(code: int, value: bytes) -> None:
        if len(value) > 255:
            raise DhcpWireError(f"DHCP option {code} exceeds 255 bytes")
        opts.append(code)
        opts.append(len(value))
        opts.extend(value)

    add_opt(OPT_MESSAGE_TYPE, bytes([message_type]))
    if client_id is not None:
        add_opt(OPT_CLIENT_ID, client_id)
    if requested_ip is not None:
        add_opt(OPT_REQUESTED_IP, _ipv4_to_bytes(requested_ip))
    if server_id is not None:
        add_opt(OPT_SERVER_ID, _ipv4_to_bytes(server_id))
    if subnet_mask is not None:
        add_opt(OPT_SUBNET_MASK, _ipv4_to_bytes(subnet_mask))
    if lease_time is not None:
        add_opt(OPT_LEASE_TIME, struct.pack("!I", lease_time))
    if routers:
        add_opt(OPT_ROUTER, b"".join(_ipv4_to_bytes(ip) for ip in routers))
    if dns_servers:
        add_opt(OPT_DNS_SERVER, b"".join(_ipv4_to_bytes(ip) for ip in dns_servers))
    if hostname:
        add_opt(OPT_HOSTNAME, hostname.encode("ascii"))
    if domain_name:
        add_opt(OPT_DOMAIN_NAME, domain_name.encode("ascii"))
    if param_req_list:
        add_opt(OPT_PARAM_REQ_LIST, bytes(param_req_list))
    if extra_options:
        for code, val in extra_options:
            add_opt(code, val)
    opts.append(OPT_END)

    packet = header + bytes(opts)
    if len(packet) < min_length:
        packet += b"\x00" * (min_length - len(packet))
    return packet


def decode_dhcp_packet(payload: bytes) -> dict[str, Any]:
    if len(payload) < 240:
        raise DhcpWireError(f"DHCP packet truncated: {len(payload)} bytes (< 240)")
    op, htype, hlen, hops, xid, secs, flags = struct.unpack("!BBBBIHH", payload[:12])
    if op not in (BOOTREQUEST, BOOTREPLY):
        raise DhcpWireError(f"invalid BOOTP op {op}")
    if htype != HTYPE_ETHERNET or hlen != HLEN_ETHERNET:
        raise DhcpWireError(f"unsupported hardware type/len: htype={htype}, hlen={hlen}")
    if payload[236:240] != DHCP_MAGIC_COOKIE:
        raise DhcpWireError(f"invalid DHCP magic cookie: {payload[236:240].hex()}")

    ciaddr = _bytes_to_ipv4(payload[12:16])
    yiaddr = _bytes_to_ipv4(payload[16:20])
    siaddr = _bytes_to_ipv4(payload[20:24])
    giaddr = _bytes_to_ipv4(payload[24:28])
    chaddr = bytes_to_mac(payload[28:34])

    options: dict[int, bytes] = {}
    offset = 240
    saw_end = False
    while offset < len(payload):
        code = payload[offset]
        offset += 1
        if code == OPT_PAD:
            continue
        if code == OPT_END:
            saw_end = True
            break
        if offset >= len(payload):
            raise DhcpWireError(f"truncated length byte for DHCP option {code}")
        length = payload[offset]
        offset += 1
        if offset + length > len(payload):
            raise DhcpWireError(
                f"truncated value for DHCP option {code}: need {length}, have {len(payload) - offset}"
            )
        val = payload[offset : offset + length]
        offset += length
        if code in options:
            options[code] += val
        else:
            options[code] = val

    if not saw_end:
        raise DhcpWireError("missing DHCP End option (255)")
    if OPT_MESSAGE_TYPE not in options or len(options[OPT_MESSAGE_TYPE]) != 1:
        raise DhcpWireError("missing or malformed DHCP Message Type option (53)")
    msg_type = options[OPT_MESSAGE_TYPE][0]
    if msg_type not in MESSAGE_TYPE_NAMES:
        raise DhcpWireError(f"unknown DHCP message type {msg_type}")

    def parse_single_ip(opt_code: int) -> str | None:
        raw = options.get(opt_code)
        if raw is None:
            return None
        if len(raw) != 4:
            raise DhcpWireError(f"DHCP option {opt_code} must be 4 bytes, got {len(raw)}")
        return _bytes_to_ipv4(raw)

    def parse_ip_list(opt_code: int) -> list[str]:
        raw = options.get(opt_code)
        if raw is None:
            return []
        if len(raw) == 0 or len(raw) % 4 != 0:
            raise DhcpWireError(f"DHCP option {opt_code} length must be a positive multiple of 4")
        return [_bytes_to_ipv4(raw[i : i + 4]) for i in range(0, len(raw), 4)]

    def parse_u32(opt_code: int) -> int | None:
        raw = options.get(opt_code)
        if raw is None:
            return None
        if len(raw) != 4:
            raise DhcpWireError(f"DHCP option {opt_code} must be 4 bytes, got {len(raw)}")
        return struct.unpack("!I", raw)[0]

    def parse_ascii(opt_code: int) -> str | None:
        raw = options.get(opt_code)
        if raw is None:
            return None
        return raw.rstrip(b"\x00").decode("utf-8", errors="replace")

    return {
        "op": op,
        "hops": hops,
        "xid": xid,
        "secs": secs,
        "flags": flags,
        "ciaddr": ciaddr,
        "yiaddr": yiaddr,
        "siaddr": siaddr,
        "giaddr": giaddr,
        "chaddr": chaddr,
        "message_type": msg_type,
        "message_type_name": MESSAGE_TYPE_NAMES[msg_type],
        "server_id": parse_single_ip(OPT_SERVER_ID),
        "requested_ip": parse_single_ip(OPT_REQUESTED_IP),
        "subnet_mask": parse_single_ip(OPT_SUBNET_MASK),
        "lease_time": parse_u32(OPT_LEASE_TIME),
        "renewal_time": parse_u32(OPT_RENEWAL_TIME),
        "rebinding_time": parse_u32(OPT_REBINDING_TIME),
        "routers": parse_ip_list(OPT_ROUTER),
        "dns_servers": parse_ip_list(OPT_DNS_SERVER),
        "domain_name": parse_ascii(OPT_DOMAIN_NAME),
        "hostname": parse_ascii(OPT_HOSTNAME),
        "message": parse_ascii(OPT_MESSAGE),
        "option_codes": sorted(options.keys()),
        "packet_len": len(payload),
    }


def encode_dhcp_ethernet_frame(
    *,
    src_mac: str,
    dst_mac: str,
    src_ip: str,
    dst_ip: str,
    src_port: int,
    dst_port: int,
    dhcp_payload: bytes,
    ip_id: int = 0x4267,
) -> bytes:
    eth_hdr = mac_to_bytes(dst_mac) + mac_to_bytes(src_mac) + struct.pack("!H", ETH_P_IP)
    src_ip_raw = _ipv4_to_bytes(src_ip)
    dst_ip_raw = _ipv4_to_bytes(dst_ip)

    udp_len = 8 + len(dhcp_payload)
    udp_hdr_zero = struct.pack("!HHHH", src_port, dst_port, udp_len, 0)
    pseudo = src_ip_raw + dst_ip_raw + struct.pack("!BBH", 0, IPPROTO_UDP, udp_len)
    udp_csum = _internet_checksum(pseudo + udp_hdr_zero + dhcp_payload)
    if udp_csum == 0:
        udp_csum = 0xFFFF
    udp_hdr = struct.pack("!HHHH", src_port, dst_port, udp_len, udp_csum)

    ip_total_len = 20 + udp_len
    ip_hdr_zero = struct.pack(
        "!BBHHHBBH4s4s",
        0x45,
        0,
        ip_total_len,
        ip_id & 0xFFFF,
        0,
        64,
        IPPROTO_UDP,
        0,
        src_ip_raw,
        dst_ip_raw,
    )
    ip_csum = _internet_checksum(ip_hdr_zero)
    ip_hdr = struct.pack(
        "!BBHHHBBH4s4s",
        0x45,
        0,
        ip_total_len,
        ip_id & 0xFFFF,
        0,
        64,
        IPPROTO_UDP,
        ip_csum,
        src_ip_raw,
        dst_ip_raw,
    )
    return eth_hdr + ip_hdr + udp_hdr + dhcp_payload


def decode_dhcp_ethernet_frame(frame: bytes) -> dict[str, Any] | None:
    """Decode an Ethernet frame carrying IPv4/UDP DHCP (ports 67/68).

    Returns None for non-IPv4, non-UDP, or non-DHCP-port traffic.
    Raises DhcpWireError if a UDP 67/68 datagram has malformed DHCP content.
    """
    if len(frame) < 14 + 20 + 8:
        return None
    ethertype = struct.unpack("!H", frame[12:14])[0]
    if ethertype != ETH_P_IP:
        return None
    version_ihl = frame[14]
    if (version_ihl >> 4) != 4:
        return None
    ihl = (version_ihl & 0x0F) * 4
    if ihl < 20 or len(frame) < 14 + ihl + 8:
        return None
    if frame[14 + 9] != IPPROTO_UDP:
        return None
    ip_total_len = struct.unpack("!H", frame[14 + 2 : 14 + 4])[0]
    if ip_total_len < ihl + 8 or 14 + ip_total_len > len(frame):
        return None

    udp_start = 14 + ihl
    src_port, dst_port, udp_len, _udp_csum = struct.unpack(
        "!HHHH", frame[udp_start : udp_start + 8]
    )
    if (src_port, dst_port) not in (
        (DHCP_CLIENT_PORT, DHCP_SERVER_PORT),
        (DHCP_SERVER_PORT, DHCP_CLIENT_PORT),
        (DHCP_SERVER_PORT, DHCP_SERVER_PORT),
    ):
        return None
    if udp_len < 8 or udp_start + udp_len > 14 + ip_total_len:
        raise DhcpWireError(f"truncated UDP DHCP datagram: udp_len={udp_len}")

    dhcp_payload = frame[udp_start + 8 : udp_start + udp_len]
    decoded = decode_dhcp_packet(dhcp_payload)
    decoded["src_mac"] = bytes_to_mac(frame[6:12])
    decoded["dst_mac"] = bytes_to_mac(frame[0:6])
    decoded["src_ip"] = _bytes_to_ipv4(frame[14 + 12 : 14 + 16])
    decoded["dst_ip"] = _bytes_to_ipv4(frame[14 + 16 : 14 + 20])
    decoded["src_port"] = src_port
    decoded["dst_port"] = dst_port
    return decoded


def build_malformed_dhcp_frame(
    src_mac: str,
    *,
    dst_mac: str = BROADCAST_MAC,
    src_ip: str = ZERO_IP,
    dst_ip: str = BROADCAST_IP,
) -> bytes:
    """Build a deliberately truncated BOOTP/UDP-67 frame with a bogus magic cookie."""
    bad_payload = (
        struct.pack("!BBBBIHH", BOOTREQUEST, HTYPE_ETHERNET, HLEN_ETHERNET, 0, 0xDEADBEEF, 0, FLAG_BROADCAST)
        + b"\x00" * 32
        + b"\xde\xad\xbe\xef"
    )
    return encode_dhcp_ethernet_frame(
        src_mac=src_mac,
        dst_mac=dst_mac,
        src_ip=src_ip,
        dst_ip=dst_ip,
        src_port=DHCP_CLIENT_PORT,
        dst_port=DHCP_SERVER_PORT,
        dhcp_payload=bad_payload,
    )
