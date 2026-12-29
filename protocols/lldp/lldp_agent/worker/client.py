#!/usr/bin/env python3
"""Independent IEEE 802.1AB LLDP verification peer for Protocol Target Lab."""

from __future__ import annotations

import argparse
import json
from pathlib import Path
import socket
import sys
import time
from typing import Any
import urllib.error
import urllib.request
import uuid

from lldp_wire import (
    CHASSIS_SUBTYPE_MAC,
    LLDP_ETHERTYPE,
    LLDP_NEAREST_BRIDGE_MAC,
    LldpConfigError,
    LldpWireError,
    PORT_SUBTYPE_IFNAME,
    build_malformed_frame,
    build_shutdown_frame,
    config_sha256,
    decode_ethernet_frame,
    encode_ethernet_frame,
    encode_lldpdu,
    validate_config,
)

CASES = (
    "RX_ADVERTISEMENT",
    "TX_NEIGHBOR_DISCOVERY",
    "MALFORMED_RESILIENCE",
    "ALL",
)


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
    if snapshot.get("protocol") != "lldp" or snapshot.get("schema_version") != 1:
        raise RuntimeError("observer protocol/schema mismatch")
    if snapshot.get("config_sha256") != expected_hash:
        raise RuntimeError("observer config_sha256 mismatch")
    if expected_boot_id and snapshot.get("boot_id") != expected_boot_id:
        raise RuntimeError("observer boot_id mismatch")
    if expected_runtime_id and snapshot.get("runtime_id") != expected_runtime_id:
        raise RuntimeError("observer runtime_id mismatch")
    lldpd = snapshot.get("lldpd")
    if not isinstance(lldpd, dict) or not lldpd.get("ready"):
        raise RuntimeError("lldpd daemon is not ready")


def _open_lldp_socket(ifname: str) -> socket.socket:
    sock = socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(LLDP_ETHERTYPE))
    sock.bind((ifname, LLDP_ETHERTYPE))
    sock.settimeout(0.25)
    return sock


def _find_neighbor(
    neighbors: list[dict[str, Any]],
    *,
    system_name: str,
    chassis_id: str,
    port_id: str,
) -> dict[str, Any] | None:
    for item in neighbors:
        if (
            item.get("system_name") == system_name
            and str(item.get("chassis_id") or "").lower() == chassis_id.lower()
            and item.get("port_id") == port_id
        ):
            return item
    return None


def _check_rx_advertisement(
    sock: socket.socket,
    config: dict[str, Any],
    *,
    peer_mac: str,
    observer_host: str,
    observer_port: int,
) -> tuple[dict[str, Any], int, int]:
    started = time.monotonic()
    agent_mac = config["agent_mac"]
    expected_ttl = config["tx_interval"] * config["tx_hold"]
    tx_count = 0
    rx_count = 0

    if config["receive_only"]:
        window = min(max(float(config["tx_interval"]) + 2.0, 4.0), 10.0)
        deadline = started + window
        unexpected: dict[str, Any] | None = None
        while time.monotonic() < deadline:
            try:
                frame, addr = sock.recvfrom(2048)
            except socket.timeout:
                continue
            if len(addr) >= 3 and addr[2] == socket.PACKET_OUTGOING:
                continue
            try:
                decoded = decode_ethernet_frame(frame)
            except LldpWireError:
                continue
            if decoded["src_mac"] == agent_mac:
                rx_count += 1
                unexpected = decoded
                break
        elapsed = round(time.monotonic() - started, 3)
        if unexpected is not None:
            return (
                {
                    "name": "RX_ADVERTISEMENT",
                    "passed": False,
                    "seconds": elapsed,
                    "error": "receive_only=true agent unexpectedly transmitted an LLDPDU",
                    "request": {
                        "mode": "receive_only_silence_window",
                        "window_seconds": window,
                        "agent_mac": agent_mac,
                    },
                    "response": unexpected,
                },
                0,
                rx_count,
            )
        return (
            {
                "name": "RX_ADVERTISEMENT",
                "passed": True,
                "seconds": elapsed,
                "request": {
                    "mode": "receive_only_silence_window",
                    "window_seconds": window,
                    "agent_mac": agent_mac,
                },
                "response": {
                    "observed_tx_frames_from_agent": 0,
                    "receive_only_verified": True,
                },
            },
            0,
            0,
        )

    use_fast_tx_trigger = config["tx_interval"] > 10
    trigger_sys_name = f"plab-fasttx-{uuid.uuid4().hex[:6]}"
    trigger_port_id = "peer-fasttx"
    wait_budget = 10.0 if use_fast_tx_trigger else max(float(config["tx_interval"]) * 2.0 + 4.0, 8.0)
    matched_frame: dict[str, Any] | None = None
    last_mismatch: str | None = None

    try:
        if use_fast_tx_trigger:
            # For long tx_interval (> 10s, up to 300s), IEEE 802.1AB fast-TX (txFastInit)
            # causes lldpd to transmit its configured LLDPDU immediately upon learning a
            # new neighbor. Always send TTL=0 shutdown in finally so no temporary peer lingers.
            trigger_frame = encode_ethernet_frame(
                src_mac=peer_mac,
                payload=encode_lldpdu(
                    chassis_id=peer_mac,
                    port_id=trigger_port_id,
                    ttl=30,
                    chassis_subtype=CHASSIS_SUBTYPE_MAC,
                    port_subtype=PORT_SUBTYPE_IFNAME,
                    system_name=trigger_sys_name,
                    port_description="Fast-TX trigger port",
                    system_description="IEEE 802.1AB fast-TX trigger",
                ),
            )
            sock.send(trigger_frame)
            tx_count += 1

        deadline = time.monotonic() + wait_budget
        while time.monotonic() < deadline:
            try:
                frame, addr = sock.recvfrom(2048)
            except socket.timeout:
                continue
            if len(addr) >= 3 and addr[2] == socket.PACKET_OUTGOING:
                continue
            try:
                decoded = decode_ethernet_frame(frame)
            except LldpWireError:
                continue
            if decoded["src_mac"] != agent_mac:
                continue
            rx_count += 1
            matched_frame = decoded
            mismatches: list[str] = []
            if decoded["dst_mac"] != LLDP_NEAREST_BRIDGE_MAC:
                mismatches.append(f"dst_mac={decoded['dst_mac']} != {LLDP_NEAREST_BRIDGE_MAC}")
            if not decoded.get("chassis_id"):
                mismatches.append("missing chassis_id")
            if not decoded.get("port_id"):
                mismatches.append("missing port_id")
            if decoded["ttl"] != expected_ttl:
                mismatches.append(f"ttl={decoded['ttl']} != {expected_ttl}")
            if decoded["system_name"] != config["system_name"]:
                mismatches.append(
                    f"system_name={decoded['system_name']!r} != {config['system_name']!r}"
                )
            if decoded["system_description"] != config["system_description"]:
                mismatches.append(
                    f"system_description={decoded['system_description']!r} != {config['system_description']!r}"
                )
            if decoded["port_description"] != config["port_description"]:
                mismatches.append(
                    f"port_description={decoded['port_description']!r} != {config['port_description']!r}"
                )
            if not mismatches:
                last_mismatch = None
                break
            last_mismatch = "; ".join(mismatches)
    finally:
        if use_fast_tx_trigger:
            shutdown = build_shutdown_frame(
                src_mac=peer_mac,
                chassis_id=peer_mac,
                port_id=trigger_port_id,
                chassis_subtype=CHASSIS_SUBTYPE_MAC,
                port_subtype=PORT_SUBTYPE_IFNAME,
            )
            try:
                sock.send(shutdown)
                tx_count += 1
            except OSError:
                pass
            clean_deadline = time.monotonic() + 4.0
            while time.monotonic() < clean_deadline:
                try:
                    snap = _fetch_observer(observer_host, observer_port)
                    if (
                        _find_neighbor(
                            snap.get("lldpd", {}).get("neighbors", []),
                            system_name=trigger_sys_name,
                            chassis_id=peer_mac,
                            port_id=trigger_port_id,
                        )
                        is None
                    ):
                        break
                except Exception:
                    break
                time.sleep(0.15)

    elapsed = round(time.monotonic() - started, 3)
    if matched_frame is not None and last_mismatch is None:
        return (
            {
                "name": "RX_ADVERTISEMENT",
                "passed": True,
                "seconds": elapsed,
                "request": {
                    "mode": "fast_tx_trigger_lldpdu" if use_fast_tx_trigger else "listen_agent_lldpdu",
                    "expected_src_mac": agent_mac,
                    "expected_dst_mac": LLDP_NEAREST_BRIDGE_MAC,
                    "expected_ttl": expected_ttl,
                    "expected_system_name": config["system_name"],
                    "expected_system_description": config["system_description"],
                    "expected_port_description": config["port_description"],
                },
                "response": matched_frame,
            },
            tx_count,
            rx_count,
        )

    error_msg = (
        f"received LLDPDU from {agent_mac} with mismatched TLVs: {last_mismatch}"
        if matched_frame is not None
        else f"no LLDPDU received from {agent_mac} within {wait_budget:.1f}s"
    )
    return (
        {
            "name": "RX_ADVERTISEMENT",
            "passed": False,
            "seconds": elapsed,
            "error": error_msg,
            "request": {
                "mode": "fast_tx_trigger_lldpdu" if use_fast_tx_trigger else "listen_agent_lldpdu",
                "expected_src_mac": agent_mac,
                "expected_ttl": expected_ttl,
            },
            "response": matched_frame or {"received": False},
        },
        tx_count,
        rx_count,
    )


def _check_tx_neighbor_discovery(
    sock: socket.socket,
    *,
    peer_mac: str,
    observer_host: str,
    observer_port: int,
) -> tuple[dict[str, Any], int, int]:
    started = time.monotonic()
    tag = uuid.uuid4().hex[:6]
    peer_sys_name = f"plab-verify-peer-{tag}"
    peer_port_id = "peer-eth0"
    peer_port_desc = "Protocol Target Lab Verification Peer Port"
    peer_sys_desc = "Protocol Target Lab LLDP Verification Peer"
    peer_ttl = 120
    tx_count = 0

    lldpdu = encode_lldpdu(
        chassis_id=peer_mac,
        port_id=peer_port_id,
        ttl=peer_ttl,
        chassis_subtype=CHASSIS_SUBTYPE_MAC,
        port_subtype=PORT_SUBTYPE_IFNAME,
        port_description=peer_port_desc,
        system_name=peer_sys_name,
        system_description=peer_sys_desc,
    )
    frame = encode_ethernet_frame(src_mac=peer_mac, payload=lldpdu)

    learned: dict[str, Any] | None = None
    cleaned_up = False
    error_msg: str | None = None

    try:
        sock.send(frame)
        tx_count += 1

        deadline = time.monotonic() + 6.0
        while time.monotonic() < deadline:
            snap = _fetch_observer(observer_host, observer_port)
            neighbors = snap.get("lldpd", {}).get("neighbors", [])
            found = _find_neighbor(
                neighbors,
                system_name=peer_sys_name,
                chassis_id=peer_mac,
                port_id=peer_port_id,
            )
            if found is not None:
                learned = found
                break
            time.sleep(0.2)

        if learned is None:
            error_msg = f"lldpd did not learn synthetic neighbor {peer_sys_name} within 6.0s"
        else:
            mismatches: list[str] = []
            if learned.get("ttl") != peer_ttl:
                mismatches.append(f"ttl={learned.get('ttl')} != {peer_ttl}")
            if learned.get("port_description") != peer_port_desc:
                mismatches.append(
                    f"port_description={learned.get('port_description')!r} != {peer_port_desc!r}"
                )
            if learned.get("system_description") != peer_sys_desc:
                mismatches.append(
                    f"system_description={learned.get('system_description')!r} != {peer_sys_desc!r}"
                )
            if mismatches:
                error_msg = "learned neighbor field mismatch: " + "; ".join(mismatches)
    finally:
        shutdown = build_shutdown_frame(
            src_mac=peer_mac,
            chassis_id=peer_mac,
            port_id=peer_port_id,
            chassis_subtype=CHASSIS_SUBTYPE_MAC,
            port_subtype=PORT_SUBTYPE_IFNAME,
        )
        try:
            sock.send(shutdown)
            tx_count += 1
        except OSError:
            pass
        cleanup_deadline = time.monotonic() + 5.0
        while time.monotonic() < cleanup_deadline:
            try:
                snap = _fetch_observer(observer_host, observer_port)
                neighbors = snap.get("lldpd", {}).get("neighbors", [])
                if (
                    _find_neighbor(
                        neighbors,
                        system_name=peer_sys_name,
                        chassis_id=peer_mac,
                        port_id=peer_port_id,
                    )
                    is None
                ):
                    cleaned_up = True
                    break
            except Exception:
                break
            time.sleep(0.2)

    if error_msg is None and not cleaned_up:
        error_msg = f"lldpd did not clear neighbor {peer_sys_name} after TTL=0 shutdown LLDPDU"

    elapsed = round(time.monotonic() - started, 3)
    return (
        {
            "name": "TX_NEIGHBOR_DISCOVERY",
            "passed": error_msg is None,
            "seconds": elapsed,
            **({"error": error_msg} if error_msg else {}),
            "request": {
                "src_mac": peer_mac,
                "dst_mac": LLDP_NEAREST_BRIDGE_MAC,
                "chassis_id": peer_mac,
                "port_id": peer_port_id,
                "system_name": peer_sys_name,
                "system_description": peer_sys_desc,
                "port_description": peer_port_desc,
                "ttl": peer_ttl,
                "shutdown_ttl_zero_sent": True,
            },
            "response": {
                "learned_neighbor": learned,
                "cleared_after_shutdown": cleaned_up,
            },
        },
        tx_count,
        0,
    )


def _check_malformed_resilience(
    sock: socket.socket,
    *,
    peer_mac: str,
    observer_host: str,
    observer_port: int,
) -> tuple[dict[str, Any], int, int]:
    started = time.monotonic()
    before = _fetch_observer(observer_host, observer_port)
    pid_before = before.get("lldpd", {}).get("pid")
    malformed_before = int(before.get("counters", {}).get("malformed_rx_frames", 0))
    tx_count = 0

    bad_frame = build_malformed_frame(peer_mac)
    sock.send(bad_frame)
    tx_count += 1

    # Wait briefly for passive observer to record the malformed frame and verify lldpd stayed alive.
    observed_malformed = malformed_before
    after_bad = before
    deadline = time.monotonic() + 3.0
    while time.monotonic() < deadline:
        after_bad = _fetch_observer(observer_host, observer_port)
        observed_malformed = int(after_bad.get("counters", {}).get("malformed_rx_frames", 0))
        if observed_malformed > malformed_before:
            break
        time.sleep(0.15)

    # Confirm lldpd still parses valid neighbor frames after malformed input.
    probe_name = f"plab-resilience-{uuid.uuid4().hex[:6]}"
    probe_port = "peer-res0"
    probe_frame = encode_ethernet_frame(
        src_mac=peer_mac,
        payload=encode_lldpdu(
            chassis_id=peer_mac,
            port_id=probe_port,
            ttl=60,
            chassis_subtype=CHASSIS_SUBTYPE_MAC,
            port_subtype=PORT_SUBTYPE_IFNAME,
            system_name=probe_name,
            port_description="Resilience Probe Port",
            system_description="Post-malformed LLDP probe",
        ),
    )
    learned_probe: dict[str, Any] | None = None
    probe_cleared = False
    try:
        sock.send(probe_frame)
        tx_count += 1
        probe_deadline = time.monotonic() + 5.0
        while time.monotonic() < probe_deadline:
            snap = _fetch_observer(observer_host, observer_port)
            found = _find_neighbor(
                snap.get("lldpd", {}).get("neighbors", []),
                system_name=probe_name,
                chassis_id=peer_mac,
                port_id=probe_port,
            )
            if found is not None:
                learned_probe = found
                break
            time.sleep(0.2)
    finally:
        shutdown = build_shutdown_frame(
            src_mac=peer_mac,
            chassis_id=peer_mac,
            port_id=probe_port,
            chassis_subtype=CHASSIS_SUBTYPE_MAC,
            port_subtype=PORT_SUBTYPE_IFNAME,
        )
        try:
            sock.send(shutdown)
            tx_count += 1
        except OSError:
            pass
        clean_deadline = time.monotonic() + 4.0
        while time.monotonic() < clean_deadline:
            try:
                snap = _fetch_observer(observer_host, observer_port)
                if (
                    _find_neighbor(
                        snap.get("lldpd", {}).get("neighbors", []),
                        system_name=probe_name,
                        chassis_id=peer_mac,
                        port_id=probe_port,
                    )
                    is None
                ):
                    probe_cleared = True
                    break
            except Exception:
                break
            time.sleep(0.2)

    final_snap = _fetch_observer(observer_host, observer_port)
    pid_after = final_snap.get("lldpd", {}).get("pid")
    ready_after = bool(final_snap.get("lldpd", {}).get("ready"))

    errors: list[str] = []
    if not ready_after or pid_after != pid_before:
        errors.append(f"lldpd unhealthy or restarted (pid {pid_before} -> {pid_after}, ready={ready_after})")
    if observed_malformed <= malformed_before:
        errors.append("malformed LLDP frame was not observed on agent data interface")
    if learned_probe is None:
        errors.append("lldpd failed to learn subsequent valid LLDPDU after malformed frame")
    elif not probe_cleared:
        errors.append("lldpd failed to clear resilience probe neighbor after TTL=0")

    elapsed = round(time.monotonic() - started, 3)
    return (
        {
            "name": "MALFORMED_RESILIENCE",
            "passed": not errors,
            "seconds": elapsed,
            **({"error": "; ".join(errors)} if errors else {}),
            "request": {
                "malformed_frame_len": len(bad_frame),
                "malformed_hex": bad_frame.hex(),
                "followup_probe_system_name": probe_name,
            },
            "response": {
                "lldpd_pid_before": pid_before,
                "lldpd_pid_after": pid_after,
                "lldpd_ready_after": ready_after,
                "malformed_rx_before": malformed_before,
                "malformed_rx_after": observed_malformed,
                "followup_probe_learned": learned_probe is not None,
                "followup_probe_cleared": probe_cleared,
            },
        },
        tx_count,
        0,
    )


def main() -> int:
    parser = argparse.ArgumentParser(description="Protocol Target Lab LLDP verification peer")
    parser.add_argument("--config-json", required=True)
    parser.add_argument("--interface", default="auto")
    parser.add_argument("--observer-host", required=True)
    parser.add_argument("--observer-port", type=int, default=18090)
    parser.add_argument("--expected-boot-id", default=None)
    parser.add_argument("--expected-runtime-id", default=None)
    parser.add_argument("--method", "--case", dest="method", default="ALL")
    parser.add_argument("--path", default="lldp")
    args = parser.parse_args()

    started = time.monotonic()
    try:
        config = validate_config(json.loads(args.config_json))
    except (json.JSONDecodeError, LldpConfigError) as exc:
        report = {
            "protocol": "lldp",
            "passed": False,
            "error": f"invalid LLDP config: {exc}",
            "checks": [],
            "summary": {"total": 0, "passed": 0, "failed": 0, "tx_frames": 0, "rx_frames": 0},
            "seconds": round(time.monotonic() - started, 3),
        }
        print(json.dumps(report, ensure_ascii=False), flush=True)
        return 1

    method = args.method
    if method not in CASES:
        report = {
            "protocol": "lldp",
            "passed": False,
            "error": f"unsupported LLDP verification case: {method}",
            "checks": [],
            "summary": {"total": 0, "passed": 0, "failed": 0, "tx_frames": 0, "rx_frames": 0},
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
        ifname, actual_mac = _find_peer_interface(config["test_peer_mac"], args.interface)
        sock = _open_lldp_socket(ifname)
        try:
            selected = (
                ["RX_ADVERTISEMENT", "TX_NEIGHBOR_DISCOVERY", "MALFORMED_RESILIENCE"]
                if method == "ALL"
                else [method]
            )
            for case_name in selected:
                if case_name == "RX_ADVERTISEMENT":
                    chk, tx_n, rx_n = _check_rx_advertisement(
                        sock,
                        config,
                        peer_mac=actual_mac,
                        observer_host=args.observer_host,
                        observer_port=args.observer_port,
                    )
                elif case_name == "TX_NEIGHBOR_DISCOVERY":
                    chk, tx_n, rx_n = _check_tx_neighbor_discovery(
                        sock,
                        peer_mac=actual_mac,
                        observer_host=args.observer_host,
                        observer_port=args.observer_port,
                    )
                else:
                    chk, tx_n, rx_n = _check_malformed_resilience(
                        sock,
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
            "protocol": "lldp",
            "passed": False,
            "error": str(exc),
            "checks": checks,
            "summary": {
                "total": len(checks),
                "passed": sum(1 for c in checks if c.get("passed")),
                "failed": sum(1 for c in checks if not c.get("passed")),
                "tx_frames": total_tx,
                "rx_frames": total_rx,
            },
            "seconds": round(time.monotonic() - started, 3),
        }
        print(json.dumps(report, ensure_ascii=False), flush=True)
        return 1

    passed_count = sum(1 for c in checks if c.get("passed"))
    failed_count = len(checks) - passed_count
    all_passed = bool(checks) and failed_count == 0
    report = {
        "protocol": "lldp",
        "passed": all_passed,
        "checks": checks,
        "summary": {
            "total": len(checks),
            "passed": passed_count,
            "failed": failed_count,
            "tx_frames": total_tx,
            "rx_frames": total_rx,
        },
        "seconds": round(time.monotonic() - started, 3),
    }
    print(json.dumps(report, ensure_ascii=False), flush=True)
    return 0 if all_passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
