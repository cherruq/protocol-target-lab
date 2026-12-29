#!/usr/bin/env python3
"""Independent RFC 2131 DHCPv4 verification peer for Protocol Target Lab."""

from __future__ import annotations

import argparse
import ipaddress
import json
from pathlib import Path
import random
import socket
import sys
import time
from typing import Any
import urllib.error
import urllib.request
import uuid

from dhcp_wire import (
    BOOTREQUEST,
    BROADCAST_IP,
    BROADCAST_MAC,
    DHCP_CLIENT_PORT,
    DHCP_SERVER_PORT,
    DhcpConfigError,
    DhcpWireError,
    ETH_P_IP,
    FLAG_BROADCAST,
    MSG_ACK,
    MSG_DISCOVER,
    MSG_NAK,
    MSG_OFFER,
    MSG_RELEASE,
    MSG_REQUEST,
    OPT_DNS_SERVER,
    OPT_DOMAIN_NAME,
    OPT_LEASE_TIME,
    OPT_ROUTER,
    OPT_SERVER_ID,
    OPT_SUBNET_MASK,
    ZERO_IP,
    build_malformed_dhcp_frame,
    config_sha256,
    decode_dhcp_ethernet_frame,
    encode_dhcp_ethernet_frame,
    encode_dhcp_packet,
    mac_to_bytes,
    validate_config,
)

CASES = (
    "DORA_LEASE",
    "RENEW_NAK",
    "MALFORMED_RESILIENCE",
    "ALL",
)

STANDARD_PRL = [
    OPT_SUBNET_MASK,
    OPT_ROUTER,
    OPT_DNS_SERVER,
    OPT_DOMAIN_NAME,
    OPT_LEASE_TIME,
    OPT_SERVER_ID,
]


def _find_peer_interface(expected_mac: str, requested: str) -> tuple[str, str]:
    net_root = Path("/sys/class/net")
    if requested != "auto":
        entry = net_root / requested
        mac = (entry / "address").read_text(encoding="utf-8").strip().lower()
        return requested, mac
    for entry in sorted(net_root.iterdir(), key=lambda p: p.name):
        if entry.name == "lo":
            continue
        try:
            if int((entry / "type").read_text(encoding="utf-8").strip()) != 1:
                continue
            mac = (entry / "address").read_text(encoding="utf-8").strip().lower()
        except (OSError, ValueError):
            continue
        if mac == expected_mac:
            return entry.name, mac
    raise RuntimeError(f"peer data interface with MAC {expected_mac} not found")


def _fetch_observer(host: str, port: int, timeout: float = 2.0) -> dict[str, Any]:
    url = f"http://{host}:{port}/v1/status"
    req = urllib.request.Request(url, method="GET")
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    with opener.open(req, timeout=timeout) as resp:
        if resp.status != 200:
            raise RuntimeError(f"observer returned HTTP {resp.status}")
        raw = resp.read(65537)
        if len(raw) > 65536:
            raise RuntimeError("observer response exceeded 64 KiB")
        data = json.loads(raw.decode("utf-8"))
        if not isinstance(data, dict):
            raise RuntimeError("observer returned non-object JSON")
        return data


def _verify_observer_identity(
    snapshot: dict[str, Any],
    *,
    expected_hash: str,
    expected_boot_id: str | None,
    expected_runtime_id: str | None,
) -> None:
    if snapshot.get("protocol") != "dhcp" or snapshot.get("schema_version") != 1:
        raise RuntimeError("observer protocol/schema mismatch")
    if snapshot.get("config_sha256") != expected_hash:
        raise RuntimeError("observer config_sha256 mismatch")
    if expected_boot_id and snapshot.get("boot_id") != expected_boot_id:
        raise RuntimeError("observer boot_id mismatch")
    if expected_runtime_id and snapshot.get("runtime_id") != expected_runtime_id:
        raise RuntimeError("observer runtime_id mismatch")
    dm = snapshot.get("dnsmasq")
    if not isinstance(dm, dict) or not dm.get("ready"):
        raise RuntimeError("dnsmasq DHCP daemon is not ready")


def _open_dhcp_socket(ifname: str) -> socket.socket:
    sock = socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(ETH_P_IP))
    sock.bind((ifname, ETH_P_IP))
    sock.settimeout(0.2)
    return sock


def _recv_dhcp_reply(
    sock: socket.socket,
    *,
    xid: int,
    chaddr: str,
    allowed_types: set[int],
    timeout: float,
) -> dict[str, Any] | None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            frame, addr = sock.recvfrom(4096)
        except socket.timeout:
            continue
        if len(addr) >= 3 and addr[2] == socket.PACKET_OUTGOING:
            continue
        try:
            decoded = decode_dhcp_ethernet_frame(frame)
        except DhcpWireError:
            continue
        if decoded is None:
            continue
        if (
            decoded["xid"] == xid
            and decoded["chaddr"] == chaddr
            and decoded["message_type"] in allowed_types
        ):
            return decoded
    return None


def _verify_dhcp_options(
    pkt: dict[str, Any],
    config: dict[str, Any],
    *,
    expected_mask: str,
    pool_start: ipaddress.IPv4Address,
    pool_end: ipaddress.IPv4Address,
    expected_ip: str | None = None,
) -> list[str]:
    mismatches: list[str] = []
    yiaddr = ipaddress.IPv4Address(pkt["yiaddr"])
    if not (pool_start <= yiaddr <= pool_end):
        mismatches.append(f"yiaddr={yiaddr} outside [{pool_start}, {pool_end}]")
    if expected_ip is not None and str(yiaddr) != expected_ip:
        mismatches.append(f"yiaddr={yiaddr} != offered {expected_ip}")
    if pkt["server_id"] != config["server_ip"]:
        mismatches.append(f"server_id={pkt['server_id']} != {config['server_ip']}")
    if pkt["subnet_mask"] != expected_mask:
        mismatches.append(f"subnet_mask={pkt['subnet_mask']} != {expected_mask}")
    if pkt["lease_time"] != config["lease_seconds"]:
        mismatches.append(f"lease_time={pkt['lease_time']} != {config['lease_seconds']}")

    if config["router_ip"]:
        if pkt["routers"] != [config["router_ip"]]:
            mismatches.append(f"routers={pkt['routers']} != [{config['router_ip']}]")
    else:
        if pkt["routers"]:
            mismatches.append(f"routers={pkt['routers']} expected omitted")

    if config["dns_server_ip"]:
        if pkt["dns_servers"] != [config["dns_server_ip"]]:
            mismatches.append(f"dns_servers={pkt['dns_servers']} != [{config['dns_server_ip']}]")
    else:
        if pkt["dns_servers"]:
            mismatches.append(f"dns_servers={pkt['dns_servers']} expected omitted")

    if config["domain_name"]:
        if pkt["domain_name"] != config["domain_name"]:
            mismatches.append(f"domain_name={pkt['domain_name']!r} != {config['domain_name']!r}")
    else:
        if pkt["domain_name"] is not None:
            mismatches.append(f"domain_name={pkt['domain_name']!r} expected omitted")

    return mismatches


def _find_lease(leases: list[dict[str, Any]], *, mac: str, ip: str) -> dict[str, Any] | None:
    for item in leases:
        if str(item.get("mac", "")).lower() == mac.lower() and item.get("ip") == ip:
            return item
    return None


def _check_dora_lease(
    sock: socket.socket,
    config: dict[str, Any],
    *,
    peer_mac: str,
    server_mac: str,
    observer_host: str,
    observer_port: int,
) -> tuple[dict[str, Any], int, int]:
    started = time.monotonic()
    network = ipaddress.IPv4Network(config["subnet_cidr"], strict=True)
    expected_mask = str(network.netmask)
    pool_start = ipaddress.IPv4Address(config["pool_start"])
    pool_end = ipaddress.IPv4Address(config["pool_end"])

    xid = random.SystemRandom().randint(1, 0xFFFFFFFF)
    hostname = f"plab-dhcp-{uuid.uuid4().hex[:6]}"
    client_id = b"\x01" + mac_to_bytes(peer_mac)
    tx_count = 0
    rx_count = 0

    offer: dict[str, Any] | None = None
    ack: dict[str, Any] | None = None
    observed_lease: dict[str, Any] | None = None
    lease_released = False
    leased_ip: str | None = None
    errors: list[str] = []

    try:
        discover_pkt = encode_dhcp_packet(
            op=BOOTREQUEST,
            xid=xid,
            chaddr=peer_mac,
            message_type=MSG_DISCOVER,
            flags=FLAG_BROADCAST,
            hostname=hostname,
            param_req_list=STANDARD_PRL,
            client_id=client_id,
        )
        discover_frame = encode_dhcp_ethernet_frame(
            src_mac=peer_mac,
            dst_mac=BROADCAST_MAC,
            src_ip=ZERO_IP,
            dst_ip=BROADCAST_IP,
            src_port=DHCP_CLIENT_PORT,
            dst_port=DHCP_SERVER_PORT,
            dhcp_payload=discover_pkt,
        )
        sock.send(discover_frame)
        tx_count += 1

        offer = _recv_dhcp_reply(
            sock,
            xid=xid,
            chaddr=peer_mac,
            allowed_types={MSG_OFFER},
            timeout=4.0,
        )
        if offer is None:
            errors.append("no DHCPOFFER received within 4.0s")
        else:
            rx_count += 1
            offer_errors = _verify_dhcp_options(
                offer,
                config,
                expected_mask=expected_mask,
                pool_start=pool_start,
                pool_end=pool_end,
            )
            if offer_errors:
                errors.append("DHCPOFFER mismatch: " + "; ".join(offer_errors))

            offered_ip = offer["yiaddr"]
            request_pkt = encode_dhcp_packet(
                op=BOOTREQUEST,
                xid=xid,
                chaddr=peer_mac,
                message_type=MSG_REQUEST,
                flags=FLAG_BROADCAST,
                requested_ip=offered_ip,
                server_id=config["server_ip"],
                hostname=hostname,
                param_req_list=STANDARD_PRL,
                client_id=client_id,
            )
            request_frame = encode_dhcp_ethernet_frame(
                src_mac=peer_mac,
                dst_mac=BROADCAST_MAC,
                src_ip=ZERO_IP,
                dst_ip=BROADCAST_IP,
                src_port=DHCP_CLIENT_PORT,
                dst_port=DHCP_SERVER_PORT,
                dhcp_payload=request_pkt,
            )
            sock.send(request_frame)
            tx_count += 1

            ack = _recv_dhcp_reply(
                sock,
                xid=xid,
                chaddr=peer_mac,
                allowed_types={MSG_ACK, MSG_NAK},
                timeout=4.0,
            )
            if ack is None:
                errors.append("no DHCPACK received within 4.0s")
            elif ack["message_type"] != MSG_ACK:
                rx_count += 1
                errors.append(f"expected DHCPACK, received {ack['message_type_name']}")
            else:
                rx_count += 1
                leased_ip = ack["yiaddr"]
                ack_errors = _verify_dhcp_options(
                    ack,
                    config,
                    expected_mask=expected_mask,
                    pool_start=pool_start,
                    pool_end=pool_end,
                    expected_ip=offered_ip,
                )
                if ack_errors:
                    errors.append("DHCPACK mismatch: " + "; ".join(ack_errors))

                deadline = time.monotonic() + 3.0
                while time.monotonic() < deadline:
                    snap = _fetch_observer(observer_host, observer_port)
                    leases = snap.get("dnsmasq", {}).get("leases", [])
                    found = _find_lease(leases, mac=peer_mac, ip=leased_ip)
                    if found is not None:
                        observed_lease = found
                        break
                    time.sleep(0.15)
                if observed_lease is None:
                    errors.append(
                        f"lease ({peer_mac} -> {leased_ip}) not visible in observer dnsmasq.leases within 3.0s"
                    )
    finally:
        if leased_ip is not None:
            release_xid = random.SystemRandom().randint(1, 0xFFFFFFFF)
            release_pkt = encode_dhcp_packet(
                op=BOOTREQUEST,
                xid=release_xid,
                chaddr=peer_mac,
                message_type=MSG_RELEASE,
                flags=0,
                ciaddr=leased_ip,
                server_id=config["server_ip"],
                client_id=client_id,
            )
            release_frame = encode_dhcp_ethernet_frame(
                src_mac=peer_mac,
                dst_mac=server_mac,
                src_ip=leased_ip,
                dst_ip=config["server_ip"],
                src_port=DHCP_CLIENT_PORT,
                dst_port=DHCP_SERVER_PORT,
                dhcp_payload=release_pkt,
            )
            try:
                sock.send(release_frame)
                tx_count += 1
            except OSError:
                pass

            clean_deadline = time.monotonic() + 3.0
            while time.monotonic() < clean_deadline:
                try:
                    snap = _fetch_observer(observer_host, observer_port)
                    leases = snap.get("dnsmasq", {}).get("leases", [])
                    if _find_lease(leases, mac=peer_mac, ip=leased_ip) is None:
                        lease_released = True
                        break
                except Exception:
                    break
                time.sleep(0.15)

    if leased_ip is not None and not lease_released:
        errors.append(f"lease ({peer_mac} -> {leased_ip}) was not removed after DHCPRELEASE")

    elapsed = round(time.monotonic() - started, 3)
    return (
        {
            "name": "DORA_LEASE",
            "passed": not errors,
            "seconds": elapsed,
            **({"error": "; ".join(errors)} if errors else {}),
            "request": {
                "xid": f"0x{xid:08x}",
                "peer_mac": peer_mac,
                "hostname": hostname,
                "expected_subnet_mask": expected_mask,
                "expected_pool": [config["pool_start"], config["pool_end"]],
                "expected_server_id": config["server_ip"],
                "expected_lease_seconds": config["lease_seconds"],
                "expected_router_ip": config["router_ip"] or None,
                "expected_dns_server_ip": config["dns_server_ip"] or None,
                "expected_domain_name": config["domain_name"] or None,
            },
            "response": {
                "offer": offer,
                "ack": ack,
                "observed_lease": observed_lease,
                "released_cleanly": lease_released,
            },
        },
        tx_count,
        rx_count,
    )


def _check_renew_nak(
    sock: socket.socket,
    config: dict[str, Any],
    *,
    peer_mac: str,
) -> tuple[dict[str, Any], int, int]:
    started = time.monotonic()
    bogus_ip = "192.0.2.99"
    xid = random.SystemRandom().randint(1, 0xFFFFFFFF)
    client_id = b"\x01" + mac_to_bytes(peer_mac)
    tx_count = 0
    rx_count = 0
    errors: list[str] = []

    # RFC 2131 INIT-REBOOT request (ciaddr=0.0.0.0, Option 50=bogus_ip, NO Option 54)
    # causes an authoritative DHCP server to reply DHCPNAK and a non-authoritative
    # server to remain silent.
    req_pkt = encode_dhcp_packet(
        op=BOOTREQUEST,
        xid=xid,
        chaddr=peer_mac,
        message_type=MSG_REQUEST,
        flags=FLAG_BROADCAST,
        requested_ip=bogus_ip,
        client_id=client_id,
    )
    req_frame = encode_dhcp_ethernet_frame(
        src_mac=peer_mac,
        dst_mac=BROADCAST_MAC,
        src_ip=ZERO_IP,
        dst_ip=BROADCAST_IP,
        src_port=DHCP_CLIENT_PORT,
        dst_port=DHCP_SERVER_PORT,
        dhcp_payload=req_pkt,
    )
    sock.send(req_frame)
    tx_count += 1

    followup_offer: dict[str, Any] | None = None
    if config["authoritative"]:
        reply = _recv_dhcp_reply(
            sock,
            xid=xid,
            chaddr=peer_mac,
            allowed_types={MSG_NAK, MSG_ACK},
            timeout=4.0,
        )
        if reply is None:
            errors.append("authoritative=true server did not send DHCPNAK for out-of-subnet request within 4.0s")
        else:
            rx_count += 1
            if reply["message_type"] != MSG_NAK:
                errors.append(f"expected DHCPNAK, received {reply['message_type_name']}")
            elif reply["server_id"] != config["server_ip"]:
                errors.append(f"DHCPNAK server_id={reply['server_id']} != {config['server_ip']}")
    else:
        reply = _recv_dhcp_reply(
            sock,
            xid=xid,
            chaddr=peer_mac,
            allowed_types={MSG_NAK, MSG_ACK},
            timeout=2.0,
        )
        if reply is not None:
            rx_count += 1
            errors.append(
                f"authoritative=false server unexpectedly responded {reply['message_type_name']} to out-of-subnet INIT-REBOOT"
            )
        # Confirm dnsmasq stays healthy and answers a subsequent DHCPDISCOVER (no lease committed).
        probe_xid = random.SystemRandom().randint(1, 0xFFFFFFFF)
        discover_pkt = encode_dhcp_packet(
            op=BOOTREQUEST,
            xid=probe_xid,
            chaddr=peer_mac,
            message_type=MSG_DISCOVER,
            flags=FLAG_BROADCAST,
            param_req_list=STANDARD_PRL,
            client_id=client_id,
        )
        discover_frame = encode_dhcp_ethernet_frame(
            src_mac=peer_mac,
            dst_mac=BROADCAST_MAC,
            src_ip=ZERO_IP,
            dst_ip=BROADCAST_IP,
            src_port=DHCP_CLIENT_PORT,
            dst_port=DHCP_SERVER_PORT,
            dhcp_payload=discover_pkt,
        )
        sock.send(discover_frame)
        tx_count += 1
        followup_offer = _recv_dhcp_reply(
            sock,
            xid=probe_xid,
            chaddr=peer_mac,
            allowed_types={MSG_OFFER},
            timeout=4.0,
        )
        if followup_offer is None:
            errors.append("server did not answer follow-up DHCPDISCOVER after silent non-authoritative check")
        else:
            rx_count += 1

    elapsed = round(time.monotonic() - started, 3)
    return (
        {
            "name": "RENEW_NAK",
            "passed": not errors,
            "seconds": elapsed,
            **({"error": "; ".join(errors)} if errors else {}),
            "request": {
                "xid": f"0x{xid:08x}",
                "peer_mac": peer_mac,
                "invalid_requested_ip": bogus_ip,
                "authoritative": config["authoritative"],
            },
            "response": {
                "reply": reply,
                "followup_offer_received": followup_offer is not None,
                "followup_offered_ip": followup_offer["yiaddr"] if followup_offer else None,
            },
        },
        tx_count,
        rx_count,
    )


def _check_malformed_resilience(
    sock: socket.socket,
    config: dict[str, Any],
    *,
    peer_mac: str,
    observer_host: str,
    observer_port: int,
) -> tuple[dict[str, Any], int, int]:
    started = time.monotonic()
    before = _fetch_observer(observer_host, observer_port)
    pid_before = before.get("dnsmasq", {}).get("pid")
    malformed_before = int(before.get("counters", {}).get("malformed", 0))
    tx_count = 0
    rx_count = 0

    bad_frame = build_malformed_dhcp_frame(peer_mac)
    sock.send(bad_frame)
    tx_count += 1

    observed_malformed = malformed_before
    deadline = time.monotonic() + 3.0
    while time.monotonic() < deadline:
        snap = _fetch_observer(observer_host, observer_port)
        observed_malformed = int(snap.get("counters", {}).get("malformed", 0))
        if observed_malformed > malformed_before:
            break
        time.sleep(0.15)

    # Send a valid follow-up DHCPDISCOVER to verify dnsmasq survived and still serves DHCP.
    probe_xid = random.SystemRandom().randint(1, 0xFFFFFFFF)
    client_id = b"\x01" + mac_to_bytes(peer_mac)
    discover_pkt = encode_dhcp_packet(
        op=BOOTREQUEST,
        xid=probe_xid,
        chaddr=peer_mac,
        message_type=MSG_DISCOVER,
        flags=FLAG_BROADCAST,
        param_req_list=STANDARD_PRL,
        client_id=client_id,
    )
    discover_frame = encode_dhcp_ethernet_frame(
        src_mac=peer_mac,
        dst_mac=BROADCAST_MAC,
        src_ip=ZERO_IP,
        dst_ip=BROADCAST_IP,
        src_port=DHCP_CLIENT_PORT,
        dst_port=DHCP_SERVER_PORT,
        dhcp_payload=discover_pkt,
    )
    sock.send(discover_frame)
    tx_count += 1

    followup_offer = _recv_dhcp_reply(
        sock,
        xid=probe_xid,
        chaddr=peer_mac,
        allowed_types={MSG_OFFER},
        timeout=4.0,
    )
    if followup_offer is not None:
        rx_count += 1

    after = _fetch_observer(observer_host, observer_port)
    pid_after = after.get("dnsmasq", {}).get("pid")
    ready_after = bool(after.get("dnsmasq", {}).get("ready"))

    errors: list[str] = []
    if not ready_after or pid_after != pid_before:
        errors.append(f"dnsmasq unhealthy or restarted (pid {pid_before} -> {pid_after}, ready={ready_after})")
    if observed_malformed <= malformed_before:
        errors.append("malformed UDP/67 DHCP datagram was not observed on server data interface")
    if followup_offer is None:
        errors.append("dnsmasq did not answer follow-up DHCPDISCOVER after malformed datagram")
    elif followup_offer["server_id"] != config["server_ip"]:
        errors.append(
            f"follow-up DHCPOFFER server_id={followup_offer['server_id']} != {config['server_ip']}"
        )

    elapsed = round(time.monotonic() - started, 3)
    return (
        {
            "name": "MALFORMED_RESILIENCE",
            "passed": not errors,
            "seconds": elapsed,
            **({"error": "; ".join(errors)} if errors else {}),
            "request": {
                "malformed_frame_len": len(bad_frame),
                "followup_discover_xid": f"0x{probe_xid:08x}",
            },
            "response": {
                "dnsmasq_pid_before": pid_before,
                "dnsmasq_pid_after": pid_after,
                "dnsmasq_ready_after": ready_after,
                "malformed_before": malformed_before,
                "malformed_after": observed_malformed,
                "followup_offer_received": followup_offer is not None,
                "followup_offered_ip": followup_offer["yiaddr"] if followup_offer else None,
            },
        },
        tx_count,
        rx_count,
    )


def main() -> int:
    parser = argparse.ArgumentParser(description="Protocol Target Lab DHCP verification peer")
    parser.add_argument("--config-json", required=True)
    parser.add_argument("--interface", default="auto")
    parser.add_argument("--observer-host", required=True)
    parser.add_argument("--observer-port", type=int, default=18091)
    parser.add_argument("--expected-boot-id", default=None)
    parser.add_argument("--expected-runtime-id", default=None)
    parser.add_argument("--method", "--case", dest="method", default="ALL")
    parser.add_argument("--path", default="dhcp")
    args = parser.parse_args()

    started = time.monotonic()
    try:
        config = validate_config(json.loads(args.config_json))
    except (json.JSONDecodeError, DhcpConfigError) as exc:
        report = {
            "protocol": "dhcp",
            "passed": False,
            "error": f"invalid DHCP config: {exc}",
            "checks": [],
            "summary": {"total": 0, "passed": 0, "failed": 0, "tx_packets": 0, "rx_packets": 0},
            "seconds": round(time.monotonic() - started, 3),
        }
        print(json.dumps(report, ensure_ascii=False), flush=True)
        return 1

    method = args.method
    if method not in CASES:
        report = {
            "protocol": "dhcp",
            "passed": False,
            "error": f"unsupported DHCP verification case: {method}",
            "checks": [],
            "summary": {"total": 0, "passed": 0, "failed": 0, "tx_packets": 0, "rx_packets": 0},
            "seconds": round(time.monotonic() - started, 3),
        }
        print(json.dumps(report, ensure_ascii=False), flush=True)
        return 1

    expected_hash = config_sha256(config)
    checks: list[dict[str, Any]] = []
    total_tx = 0
    total_rx = 0

    try:
        initial = _fetch_observer(args.observer_host, args.observer_port)
        _verify_observer_identity(
            initial,
            expected_hash=expected_hash,
            expected_boot_id=args.expected_boot_id,
            expected_runtime_id=args.expected_runtime_id,
        )
        server_mac = str(initial.get("interfaces", {}).get("data", {}).get("mac", "")).lower()
        if not server_mac:
            raise RuntimeError("observer missing server data interface MAC")
        ifname, actual_mac = _find_peer_interface(config["test_peer_mac"], args.interface)
        sock = _open_dhcp_socket(ifname)
        try:
            selected = (
                ["DORA_LEASE", "RENEW_NAK", "MALFORMED_RESILIENCE"]
                if method == "ALL"
                else [method]
            )
            for case_name in selected:
                if case_name == "DORA_LEASE":
                    chk, tx_n, rx_n = _check_dora_lease(
                        sock,
                        config,
                        peer_mac=actual_mac,
                        server_mac=server_mac,
                        observer_host=args.observer_host,
                        observer_port=args.observer_port,
                    )
                elif case_name == "RENEW_NAK":
                    chk, tx_n, rx_n = _check_renew_nak(
                        sock,
                        config,
                        peer_mac=actual_mac,
                    )
                else:
                    chk, tx_n, rx_n = _check_malformed_resilience(
                        sock,
                        config,
                        peer_mac=actual_mac,
                        observer_host=args.observer_host,
                        observer_port=args.observer_port,
                    )
                checks.append(chk)
                total_tx += tx_n
                total_rx += rx_n
        finally:
            sock.close()
    except (OSError, RuntimeError, urllib.error.URLError, json.JSONDecodeError) as exc:
        report = {
            "protocol": "dhcp",
            "passed": False,
            "error": str(exc),
            "checks": checks,
            "summary": {
                "total": len(checks),
                "passed": sum(1 for c in checks if c.get("passed")),
                "failed": sum(1 for c in checks if not c.get("passed")),
                "tx_packets": total_tx,
                "rx_packets": total_rx,
            },
            "seconds": round(time.monotonic() - started, 3),
        }
        print(json.dumps(report, ensure_ascii=False), flush=True)
        return 1

    passed_count = sum(1 for c in checks if c.get("passed"))
    failed_count = len(checks) - passed_count
    all_passed = bool(checks) and failed_count == 0
    report = {
        "protocol": "dhcp",
        "passed": all_passed,
        "checks": checks,
        "summary": {
            "total": len(checks),
            "passed": passed_count,
            "failed": failed_count,
            "tx_packets": total_tx,
            "rx_packets": total_rx,
        },
        "seconds": round(time.monotonic() - started, 3),
    }
    print(json.dumps(report, ensure_ascii=False), flush=True)
    return 0 if all_passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
