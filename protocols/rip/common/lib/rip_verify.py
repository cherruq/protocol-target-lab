"""Shared independent RFC 1058 RIPv1 / RFC 2453 RIPv2 verification peer."""

from __future__ import annotations

import argparse
import ipaddress
import json
import socket
import time
from typing import Any
import urllib.error
import urllib.request

from rip_wire import (
    CMD_RESPONSE,
    RIP_INFINITY,
    RIP_MULTICAST_GROUP,
    RIP_PORT,
    RipConfigError,
    RipWireError,
    config_sha256,
    decode_rip_packet,
    encode_rip_request,
    encode_rip_response,
    validate_config,
)

V1_CASES = (
    "REQUEST_TABLE",
    "ROUTE_LEARN_WITHDRAW",
    "VERSION_AND_MALFORMED",
    "ALL",
)
V2_CASES = (
    "REQUEST_TABLE",
    "ROUTE_LEARN_WITHDRAW",
    "VERSION_AND_MALFORMED",
    "AUTH_REJECT",
    "ALL",
)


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
    rip_version: int,
    expected_hash: str,
    expected_boot_id: str | None,
    expected_runtime_id: str | None,
) -> None:
    if (
        snapshot.get("protocol") != "rip"
        or snapshot.get("schema_version") != 1
        or snapshot.get("rip_version") != rip_version
    ):
        raise RuntimeError("observer protocol/schema/version mismatch")
    if snapshot.get("config_sha256") != expected_hash:
        raise RuntimeError("observer config_sha256 mismatch")
    if expected_boot_id and snapshot.get("boot_id") != expected_boot_id:
        raise RuntimeError("observer boot_id mismatch")
    if expected_runtime_id and snapshot.get("runtime_id") != expected_runtime_id:
        raise RuntimeError("observer runtime_id mismatch")
    bird = snapshot.get("bird")
    if not isinstance(bird, dict) or not bird.get("ready"):
        raise RuntimeError("BIRD RIP daemon is not ready")


def _open_rip_socket(peer_ip: str) -> socket.socket:
    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM, socket.IPPROTO_UDP)
    sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    sock.bind((peer_ip, RIP_PORT))
    sock.setsockopt(socket.IPPROTO_IP, socket.IP_MULTICAST_IF, socket.inet_aton(peer_ip))
    sock.setsockopt(socket.IPPROTO_IP, socket.IP_MULTICAST_TTL, 1)
    sock.setsockopt(socket.IPPROTO_IP, socket.IP_MULTICAST_LOOP, 0)
    sock.settimeout(0.2)
    return sock


def _drain_socket(sock: socket.socket) -> None:
    sock.setblocking(False)
    try:
        while True:
            try:
                sock.recvfrom(4096)
            except BlockingIOError:
                break
    finally:
        sock.setblocking(True)
        sock.settimeout(0.2)


def _recv_rip_response(
    sock: socket.socket,
    *,
    expected_src_ip: str,
    expected_version: int,
    timeout: float,
) -> dict[str, Any] | None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            payload, addr = sock.recvfrom(4096)
        except socket.timeout:
            continue
        if addr[0] != expected_src_ip or addr[1] != RIP_PORT:
            continue
        try:
            decoded = decode_rip_packet(payload)
        except RipWireError:
            continue
        if decoded["command"] == CMD_RESPONSE and decoded["version"] == expected_version:
            return decoded
    return None


def _candidate_prefixes(rip_version: int, start_third_octet: int) -> list[ipaddress.IPv4Network]:
    """Generate synthetic candidate prefixes across >= 14 disjoint supernets.

    Because RIP config allows at most 8 advertised_routes plus 1 data subnet
    (9 networks total), spanning >= 14 disjoint /8 and /16 supernets guarantees
    a free non-colliding candidate always exists for any valid configuration.
    """
    candidates: list[ipaddress.IPv4Network] = []
    if rip_version == 1:
        # Class C /24 prefixes (192..223) across 15+ disjoint /16 blocks.
        for octet in range(start_third_octet, max(0, start_third_octet - 10), -1):
            candidates.append(ipaddress.IPv4Network(f"192.168.{octet}.0/24"))
        for net_str in (
            "198.51.100.0/24",
            "203.0.113.0/24",
            "192.0.2.0/24",
            f"198.18.{start_third_octet}.0/24",
            f"198.19.{start_third_octet}.0/24",
            f"193.10.{start_third_octet}.0/24",
            f"194.10.{start_third_octet}.0/24",
            f"195.10.{start_third_octet}.0/24",
            f"196.10.{start_third_octet}.0/24",
            f"197.10.{start_third_octet}.0/24",
            f"199.10.{start_third_octet}.0/24",
            f"200.10.{start_third_octet}.0/24",
            f"201.10.{start_third_octet}.0/24",
            f"202.10.{start_third_octet}.0/24",
            f"204.10.{start_third_octet}.0/24",
        ):
            candidates.append(ipaddress.IPv4Network(net_str))
    else:
        # VLSM /26 prefixes across 14+ completely disjoint /8 supernets.
        for octet in range(start_third_octet, max(0, start_third_octet - 10), -1):
            candidates.append(ipaddress.IPv4Network(f"10.99.{octet}.0/26"))
        for net_str in (
            f"100.64.{start_third_octet}.0/26",
            f"172.31.{start_third_octet}.0/26",
            f"192.168.{start_third_octet}.0/26",
            f"198.18.{start_third_octet}.0/26",
            "198.51.100.0/26",
            "203.0.113.0/26",
            "192.0.2.0/26",
            f"193.10.{start_third_octet}.0/26",
            f"194.10.{start_third_octet}.0/26",
            f"195.10.{start_third_octet}.0/26",
            f"196.10.{start_third_octet}.0/26",
            f"197.10.{start_third_octet}.0/26",
            f"199.10.{start_third_octet}.0/26",
            f"200.10.{start_third_octet}.0/26",
            f"201.10.{start_third_octet}.0/26",
            f"202.10.{start_third_octet}.0/26",
        ):
            candidates.append(ipaddress.IPv4Network(net_str))
    return candidates


def _pick_non_colliding_prefix(
    config: dict[str, Any],
    *,
    rip_version: int,
    start_third_octet: int,
) -> str:
    subnet = ipaddress.IPv4Network(config["subnet_cidr"], strict=True)
    advertised = [ipaddress.IPv4Network(p, strict=True) for p in config["advertised_routes"]]
    for cand in _candidate_prefixes(rip_version, start_third_octet):
        if not cand.overlaps(subnet) and not any(cand.overlaps(a) for a in advertised):
            return str(cand)
    raise RuntimeError("unable to select a non-colliding synthetic RIP test prefix")


def _find_bird_route(routes: list[dict[str, Any]], prefix: str) -> dict[str, Any] | None:
    for item in routes:
        if item.get("prefix") == prefix:
            return item
    return None


def _active_auth_password(config: dict[str, Any], rip_version: int) -> str | None:
    if rip_version == 2 and config.get("auth_mode") == "plaintext":
        return str(config["auth_password"])
    return None


def _check_request_table(
    sock: socket.socket,
    config: dict[str, Any],
    *,
    rip_version: int,
) -> tuple[dict[str, Any], int, int]:
    started = time.monotonic()
    auth_pwd = _active_auth_password(config, rip_version)
    _drain_socket(sock)
    req_pkt = encode_rip_request(rip_version, auth_password=auth_pwd)
    sock.sendto(req_pkt, (config["router_ip"], RIP_PORT))
    tx_count = 1
    rx_count = 0

    reply = _recv_rip_response(
        sock,
        expected_src_ip=config["router_ip"],
        expected_version=rip_version,
        timeout=4.0,
    )
    errors: list[str] = []
    if reply is None:
        errors.append(f"no RIPv{rip_version} Response received from {config['router_ip']}:{RIP_PORT} within 4.0s")
    else:
        rx_count += 1
        by_prefix = {e["prefix"]: e for e in reply["entries"]}
        for expected_prefix in config["advertised_routes"]:
            expected_net = ipaddress.IPv4Network(expected_prefix, strict=True)
            entry = by_prefix.get(expected_prefix)
            if entry is None:
                errors.append(f"advertised prefix {expected_prefix} missing from RIPv{rip_version} Response")
                continue
            if not (1 <= int(entry["metric"]) < RIP_INFINITY):
                errors.append(f"prefix {expected_prefix} has invalid metric {entry['metric']}")
            if rip_version == 2:
                expected_mask = str(expected_net.netmask)
                if entry["netmask"] != expected_mask:
                    errors.append(
                        f"prefix {expected_prefix} netmask {entry['netmask']} != expected VLSM mask {expected_mask}"
                    )
            else:
                if entry["netmask"] != "0.0.0.0":
                    errors.append(
                        f"RIPv1 entry {expected_prefix} carried non-zero wire netmask {entry['netmask']}"
                    )
        if rip_version == 2:
            want_auth = auth_pwd is not None
            if bool(reply["auth_present"]) != want_auth:
                errors.append(
                    f"RIPv2 Response auth_present={reply['auth_present']} != expected {want_auth}"
                )

    elapsed = round(time.monotonic() - started, 3)
    return (
        {
            "name": "REQUEST_TABLE",
            "passed": not errors,
            "seconds": elapsed,
            **({"error": "; ".join(errors)} if errors else {}),
            "request": {
                "rip_version": rip_version,
                "target": f"{config['router_ip']}:{RIP_PORT}",
                "auth_enabled": auth_pwd is not None,
                "expected_prefixes": list(config["advertised_routes"]),
            },
            "response": reply,
        },
        tx_count,
        rx_count,
    )


def _check_route_learn_withdraw(
    sock: socket.socket,
    config: dict[str, Any],
    *,
    rip_version: int,
    observer_host: str,
    observer_port: int,
) -> tuple[dict[str, Any], int, int]:
    started = time.monotonic()
    auth_pwd = _active_auth_password(config, rip_version)
    synthetic_prefix = _pick_non_colliding_prefix(config, rip_version=rip_version, start_third_octet=199)
    # Use 224.0.0.9 multicast for RIPv2 updates and router_ip unicast for RIPv1 updates.
    update_dst = RIP_MULTICAST_GROUP if rip_version == 2 else config["router_ip"]
    announced_metric = 2
    expected_bird_metric = announced_metric + 1

    tx_count = 0
    rx_count = 0
    learned_route: dict[str, Any] | None = None
    withdrawn_cleanly = False
    errors: list[str] = []

    try:
        announce_pkt = encode_rip_response(
            rip_version,
            [{"prefix": synthetic_prefix, "metric": announced_metric}],
            auth_password=auth_pwd,
        )
        sock.sendto(announce_pkt, (update_dst, RIP_PORT))
        tx_count += 1

        learn_deadline = time.monotonic() + 4.0
        while time.monotonic() < learn_deadline:
            snap = _fetch_observer(observer_host, observer_port)
            route = _find_bird_route(snap.get("bird", {}).get("routes", []), synthetic_prefix)
            if route is not None:
                learned_route = route
                break
            time.sleep(0.15)

        if learned_route is None:
            errors.append(
                f"BIRD did not install learned RIPv{rip_version} route {synthetic_prefix} within 4.0s"
            )
        else:
            if learned_route.get("source") != "rip":
                errors.append(f"learned route source={learned_route.get('source')} != 'rip'")
            if learned_route.get("next_hop") != config["peer_ip"]:
                errors.append(
                    f"learned route next_hop={learned_route.get('next_hop')} != peer_ip {config['peer_ip']}"
                )
            if learned_route.get("metric") != expected_bird_metric:
                errors.append(
                    f"learned route metric={learned_route.get('metric')} != expected {expected_bird_metric}"
                )
    finally:
        withdraw_pkt = encode_rip_response(
            rip_version,
            [{"prefix": synthetic_prefix, "metric": RIP_INFINITY}],
            auth_password=auth_pwd,
        )
        try:
            sock.sendto(withdraw_pkt, (update_dst, RIP_PORT))
            tx_count += 1
        except OSError:
            pass

        withdraw_deadline = time.monotonic() + 4.0
        while time.monotonic() < withdraw_deadline:
            try:
                snap = _fetch_observer(observer_host, observer_port)
                if _find_bird_route(snap.get("bird", {}).get("routes", []), synthetic_prefix) is None:
                    withdrawn_cleanly = True
                    break
            except Exception:
                break
            time.sleep(0.15)

    if not withdrawn_cleanly:
        errors.append(
            f"BIRD did not withdraw route {synthetic_prefix} after metric-16 poison update within 4.0s"
        )

    elapsed = round(time.monotonic() - started, 3)
    return (
        {
            "name": "ROUTE_LEARN_WITHDRAW",
            "passed": not errors,
            "seconds": elapsed,
            **({"error": "; ".join(errors)} if errors else {}),
            "request": {
                "rip_version": rip_version,
                "update_destination": f"{update_dst}:{RIP_PORT}",
                "synthetic_prefix": synthetic_prefix,
                "announced_metric": announced_metric,
                "expected_bird_metric": expected_bird_metric,
                "expected_next_hop": config["peer_ip"],
                "withdraw_metric": RIP_INFINITY,
            },
            "response": {
                "learned_route": learned_route,
                "withdrawn_cleanly": withdrawn_cleanly,
            },
        },
        tx_count,
        rx_count,
    )


def _check_version_and_malformed(
    sock: socket.socket,
    config: dict[str, Any],
    *,
    rip_version: int,
    observer_host: str,
    observer_port: int,
) -> tuple[dict[str, Any], int, int]:
    started = time.monotonic()
    auth_pwd = _active_auth_password(config, rip_version)
    before = _fetch_observer(observer_host, observer_port)
    pid_before = before.get("bird", {}).get("pid")
    malformed_before = int(before.get("counters", {}).get("malformed", 0))

    wrong_version = 2 if rip_version == 1 else 1
    wrong_prefix = _pick_non_colliding_prefix(config, rip_version=wrong_version, start_third_octet=179)

    tx_count = 0
    rx_count = 0

    wrong_ver_pkt = encode_rip_response(
        wrong_version,
        [{"prefix": wrong_prefix, "metric": 2}],
    )
    sock.sendto(wrong_ver_pkt, (config["router_ip"], RIP_PORT))
    tx_count += 1

    # 6-byte truncated UDP/520 RIP datagram (body length 2 != multiple of 20).
    malformed_pkt = bytes([CMD_RESPONSE, rip_version, 0, 0, 0xDE, 0xAD])
    sock.sendto(malformed_pkt, (config["router_ip"], RIP_PORT))
    tx_count += 1

    observed_malformed = malformed_before
    deadline = time.monotonic() + 3.0
    while time.monotonic() < deadline:
        snap = _fetch_observer(observer_host, observer_port)
        observed_malformed = int(snap.get("counters", {}).get("malformed", 0))
        if observed_malformed > malformed_before:
            break
        time.sleep(0.15)

    time.sleep(0.3)

    # Send a valid follow-up Request to verify BIRD is healthy and still serves RIP.
    _drain_socket(sock)
    req_pkt = encode_rip_request(rip_version, auth_password=auth_pwd)
    sock.sendto(req_pkt, (config["router_ip"], RIP_PORT))
    tx_count += 1
    followup = _recv_rip_response(
        sock,
        expected_src_ip=config["router_ip"],
        expected_version=rip_version,
        timeout=4.0,
    )
    if followup is not None:
        rx_count += 1

    after = _fetch_observer(observer_host, observer_port)
    pid_after = after.get("bird", {}).get("pid")
    ready_after = bool(after.get("bird", {}).get("ready"))
    wrong_route_present = _find_bird_route(after.get("bird", {}).get("routes", []), wrong_prefix) is not None

    errors: list[str] = []
    if not ready_after or pid_after != pid_before:
        errors.append(f"BIRD unhealthy or restarted (pid {pid_before} -> {pid_after}, ready={ready_after})")
    if wrong_route_present:
        errors.append(
            f"BIRD unexpectedly learned wrong-version RIPv{wrong_version} prefix {wrong_prefix} despite version only"
        )
    if observed_malformed <= malformed_before:
        errors.append("malformed UDP/520 datagram was not recorded by passive observer")
    if followup is None:
        errors.append("BIRD did not answer follow-up valid RIP Request after malformed datagram")

    elapsed = round(time.monotonic() - started, 3)
    return (
        {
            "name": "VERSION_AND_MALFORMED",
            "passed": not errors,
            "seconds": elapsed,
            **({"error": "; ".join(errors)} if errors else {}),
            "request": {
                "wrong_version_sent": wrong_version,
                "wrong_version_prefix": wrong_prefix,
                "malformed_payload_len": len(malformed_pkt),
            },
            "response": {
                "bird_pid_before": pid_before,
                "bird_pid_after": pid_after,
                "bird_ready_after": ready_after,
                "wrong_version_route_ignored": not wrong_route_present,
                "malformed_before": malformed_before,
                "malformed_after": observed_malformed,
                "followup_response_received": followup is not None,
            },
        },
        tx_count,
        rx_count,
    )


def _check_auth_reject(
    sock: socket.socket,
    config: dict[str, Any],
    *,
    observer_host: str,
    observer_port: int,
) -> tuple[dict[str, Any], int, int]:
    started = time.monotonic()
    real_pwd = str(config["auth_password"])
    wrong_pwd = "badauth!" if real_pwd != "badauth!" else "wrongpwd!"
    probe_prefix = _pick_non_colliding_prefix(config, rip_version=2, start_third_octet=159)

    tx_count = 0
    rx_count = 0
    errors: list[str] = []

    _drain_socket(sock)
    bad_req = encode_rip_request(2, auth_password=wrong_pwd)
    sock.sendto(bad_req, (config["router_ip"], RIP_PORT))
    tx_count += 1

    bad_reply = _recv_rip_response(
        sock,
        expected_src_ip=config["router_ip"],
        expected_version=2,
        timeout=1.5,
    )
    if bad_reply is not None:
        rx_count += 1
        errors.append("BIRD unexpectedly answered RIPv2 Request with invalid plaintext password")

    bad_update = encode_rip_response(
        2,
        [{"prefix": probe_prefix, "metric": 2}],
        auth_password=wrong_pwd,
    )
    sock.sendto(bad_update, (RIP_MULTICAST_GROUP, RIP_PORT))
    tx_count += 1

    time.sleep(0.6)
    snap = _fetch_observer(observer_host, observer_port)
    learned_unauth = _find_bird_route(snap.get("bird", {}).get("routes", []), probe_prefix) is not None
    if learned_unauth:
        errors.append(
            f"BIRD unexpectedly installed route {probe_prefix} from invalid-password RIPv2 Update"
        )

    # Confirm valid authenticated Request still succeeds.
    _drain_socket(sock)
    good_req = encode_rip_request(2, auth_password=real_pwd)
    sock.sendto(good_req, (config["router_ip"], RIP_PORT))
    tx_count += 1
    good_reply = _recv_rip_response(
        sock,
        expected_src_ip=config["router_ip"],
        expected_version=2,
        timeout=4.0,
    )
    if good_reply is None:
        errors.append("BIRD did not answer follow-up valid authenticated RIPv2 Request")
    else:
        rx_count += 1

    elapsed = round(time.monotonic() - started, 3)
    return (
        {
            "name": "AUTH_REJECT",
            "passed": not errors,
            "seconds": elapsed,
            **({"error": "; ".join(errors)} if errors else {}),
            "request": {
                "auth_mode": "plaintext",
                "invalid_auth_sent": True,
                "probe_prefix": probe_prefix,
            },
            "response": {
                "invalid_request_ignored": bad_reply is None,
                "invalid_update_ignored": not learned_unauth,
                "valid_followup_received": good_reply is not None,
            },
        },
        tx_count,
        rx_count,
    )


def run_rip_verify(*, rip_version: int, default_observer_port: int) -> int:
    parser = argparse.ArgumentParser(description=f"Protocol Target Lab RIPv{rip_version} verification peer")
    parser.add_argument("--config-json", required=True)
    parser.add_argument("--observer-host", required=True)
    parser.add_argument("--observer-port", type=int, default=default_observer_port)
    parser.add_argument("--expected-boot-id", default=None)
    parser.add_argument("--expected-runtime-id", default=None)
    parser.add_argument("--method", "--case", dest="method", default="ALL")
    parser.add_argument("--path", default=f"rip-v{rip_version}")
    args = parser.parse_args()

    started = time.monotonic()
    allowed_cases = V1_CASES if rip_version == 1 else V2_CASES
    secret_to_scrub: str | None = None

    def _scrub(text: str) -> str:
        if secret_to_scrub and secret_to_scrub in text:
            return text.replace(secret_to_scrub, "[REDACTED]")
        return text

    def emit_error(msg: str, checks: list[dict[str, Any]] | None = None, tx: int = 0, rx: int = 0) -> int:
        items = checks or []
        report = {
            "protocol": "rip",
            "rip_version": rip_version,
            "passed": False,
            "error": _scrub(msg),
            "checks": items,
            "summary": {
                "total": len(items),
                "passed": sum(1 for c in items if c.get("passed")),
                "failed": sum(1 for c in items if not c.get("passed")),
                "tx_packets": tx,
                "rx_packets": rx,
            },
            "seconds": round(time.monotonic() - started, 3),
        }
        print(json.dumps(report, ensure_ascii=False), flush=True)
        return 1

    try:
        raw_loaded = json.loads(args.config_json)
        if (
            rip_version == 2
            and isinstance(raw_loaded, dict)
            and raw_loaded.get("auth_mode") == "plaintext"
            and isinstance(raw_loaded.get("auth_password"), str)
            and raw_loaded["auth_password"]
        ):
            secret_to_scrub = raw_loaded["auth_password"]
        config = validate_config(raw_loaded, rip_version)
    except (json.JSONDecodeError, RipConfigError) as exc:
        return emit_error(f"invalid RIPv{rip_version} config: {exc}")

    method = args.method
    if method not in allowed_cases:
        return emit_error(f"unsupported RIPv{rip_version} verification case: {method}")
    if method == "AUTH_REJECT" and not (rip_version == 2 and config.get("auth_mode") == "plaintext"):
        return emit_error("AUTH_REJECT requires RIPv2 with auth_mode=plaintext")

    expected_hash = config_sha256(config, rip_version)
    checks: list[dict[str, Any]] = []
    total_tx = 0
    total_rx = 0

    try:
        initial = _fetch_observer(args.observer_host, args.observer_port)
        _verify_observer_identity(
            initial,
            rip_version=rip_version,
            expected_hash=expected_hash,
            expected_boot_id=args.expected_boot_id,
            expected_runtime_id=args.expected_runtime_id,
        )
        sock = _open_rip_socket(config["peer_ip"])
        try:
            if method == "ALL":
                selected = ["REQUEST_TABLE", "ROUTE_LEARN_WITHDRAW", "VERSION_AND_MALFORMED"]
                if rip_version == 2 and config.get("auth_mode") == "plaintext":
                    selected.append("AUTH_REJECT")
            else:
                selected = [method]

            for case_name in selected:
                if case_name == "REQUEST_TABLE":
                    chk, tx_n, rx_n = _check_request_table(sock, config, rip_version=rip_version)
                elif case_name == "ROUTE_LEARN_WITHDRAW":
                    chk, tx_n, rx_n = _check_route_learn_withdraw(
                        sock,
                        config,
                        rip_version=rip_version,
                        observer_host=args.observer_host,
                        observer_port=args.observer_port,
                    )
                elif case_name == "VERSION_AND_MALFORMED":
                    chk, tx_n, rx_n = _check_version_and_malformed(
                        sock,
                        config,
                        rip_version=rip_version,
                        observer_host=args.observer_host,
                        observer_port=args.observer_port,
                    )
                else:
                    chk, tx_n, rx_n = _check_auth_reject(
                        sock,
                        config,
                        observer_host=args.observer_host,
                        observer_port=args.observer_port,
                    )
                checks.append(chk)
                total_tx += tx_n
                total_rx += rx_n
        finally:
            sock.close()
    except (OSError, RuntimeError, urllib.error.URLError, json.JSONDecodeError) as exc:
        return emit_error(str(exc), checks=checks, tx=total_tx, rx=total_rx)

    passed_count = sum(1 for c in checks if c.get("passed"))
    failed_count = len(checks) - passed_count
    all_passed = bool(checks) and failed_count == 0
    report = {
        "protocol": "rip",
        "rip_version": rip_version,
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
