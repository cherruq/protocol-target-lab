#!/usr/bin/env python3
"""LLDP Agent runtime supervisor for real lldpd 1.0.23 with passive AF_PACKET and management observer."""

from __future__ import annotations

import argparse
from collections import deque
import fcntl
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import signal
import socket
import struct
import subprocess
import sys
import threading
import time
from typing import Any
import uuid

from lldp_wire import (
    LLDP_ETHERTYPE,
    LldpConfigError,
    LldpWireError,
    config_sha256,
    decode_ethernet_frame,
    parse_lldpcli_chassis,
    parse_lldpcli_neighbors,
    validate_config,
)

OBSERVER_PORT = 18090
RUN_DIR = Path("/run/protocol-target-lab")
CTL_SOCKET = str(RUN_DIR / "lldpd.socket")
PID_FILE = str(RUN_DIR / "lldpd.pid")
EMPTY_CONF = str(RUN_DIR / "empty.conf")
LLDPD_BIN = "/usr/local/sbin/lldpd"
LLDPCLI_BIN = "/usr/local/sbin/lldpcli"
LLDPD_VERSION = "1.0.23"

MAX_EVENTS = 64
MAX_RESPONSE_BYTES = 65536
MAX_OBSERVER_CONCURRENCY = 8
SIOCGIFADDR = 0x8915
LOG_LOCK = threading.Lock()


def log(event: str, **fields: Any) -> None:
    payload = {"ts": round(time.time(), 3), "event": event, **fields}
    line = json.dumps(payload, ensure_ascii=False)
    with LOG_LOCK:
        print(line, flush=True)


def _read_sysfs_str(path: Path) -> str:
    return path.read_text(encoding="utf-8").strip()


def _iface_ipv4(ifname: str) -> str | None:
    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    try:
        packed = struct.pack("256s", ifname.encode("ascii")[:15])
        res = fcntl.ioctl(sock.fileno(), SIOCGIFADDR, packed)
        return socket.inet_ntoa(res[20:24])
    except OSError:
        return None
    finally:
        sock.close()


def discover_interfaces(agent_mac: str) -> tuple[dict[str, Any], dict[str, Any]]:
    net_root = Path("/sys/class/net")
    data_iface: dict[str, Any] | None = None
    mgmt_candidates: list[dict[str, Any]] = []

    for entry in sorted(net_root.iterdir(), key=lambda p: p.name):
        name = entry.name
        if name == "lo":
            continue
        try:
            if_type = int(_read_sysfs_str(entry / "type"))
            if if_type != 1:
                continue
            mac = _read_sysfs_str(entry / "address").lower()
            ifindex = int(_read_sysfs_str(entry / "ifindex"))
            iflink = int(_read_sysfs_str(entry / "iflink"))
            mtu = int(_read_sysfs_str(entry / "mtu"))
        except (OSError, ValueError):
            continue

        info: dict[str, Any] = {
            "name": name,
            "ifindex": ifindex,
            "iflink": iflink,
            "mac": mac,
            "mtu": mtu,
        }
        ipv4 = _iface_ipv4(name)
        if ipv4:
            info["ipv4"] = ipv4

        if mac == agent_mac:
            if data_iface is not None:
                raise RuntimeError(f"duplicate data interface matching agent_mac {agent_mac}")
            data_iface = info
        elif ipv4 and not ipv4.startswith("127."):
            mgmt_candidates.append(info)

    if data_iface is None:
        raise RuntimeError(f"data interface with agent_mac {agent_mac} not found")
    if len(mgmt_candidates) != 1:
        raise RuntimeError(
            f"expected exactly 1 management interface with IPv4, found {len(mgmt_candidates)}"
        )
    return mgmt_candidates[0], data_iface


def run_lldpcli(*args: str, fmt: str | None = None, timeout: float = 3.0) -> str:
    cmd = [LLDPCLI_BIN, "-u", CTL_SOCKET]
    if fmt is not None:
        cmd.extend(["-f", fmt])
    # Terminate getopt parsing before subcommand tokens so description values
    # starting with '-' (e.g. "-v ...") are never misinterpreted as lldpcli flags.
    cmd.append("--")
    cmd.extend(args)
    completed = subprocess.run(
        cmd,
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )
    if completed.returncode != 0:
        detail = (completed.stderr or completed.stdout).strip()
        raise RuntimeError(f"lldpcli {' '.join(args)} failed (rc={completed.returncode}): {detail}")
    return completed.stdout


def configure_lldpd(config: dict[str, Any], data_iface_name: str) -> None:
    commands: list[tuple[str, ...]] = [
        ("configure", "system", "hostname", config["system_name"]),
        ("configure", "system", "description", config["system_description"]),
        ("configure", "lldp", "tx-interval", str(config["tx_interval"])),
        ("configure", "lldp", "tx-hold", str(config["tx_hold"])),
        ("configure", "ports", data_iface_name, "lldp", "portdescription", config["port_description"]),
        (
            "configure",
            "lldp",
            "status",
            "rx-only" if config["receive_only"] else "rx-and-tx",
        ),
        ("resume",),
    ]
    for args in commands:
        run_lldpcli(*args, timeout=4.0)


class TelemetryState:
    def __init__(
        self,
        *,
        boot_id: str,
        runtime_id: str,
        config: dict[str, Any],
        cfg_hash: str,
        mgmt_iface: dict[str, Any],
        data_iface: dict[str, Any],
    ) -> None:
        self.boot_id = boot_id
        self.runtime_id = runtime_id
        self.config = config
        self.config_sha256 = cfg_hash
        self.mgmt_iface = mgmt_iface
        self.data_iface = data_iface

        self.lock = threading.Lock()
        self.cli_lock = threading.Lock()
        self.last_heartbeat = time.monotonic()
        self.worker_ready = False
        self.lldpd_pid: int | None = None
        self.lldpd_ready = False

        self.tx_frames = 0
        self.rx_frames = 0
        self.malformed_rx_frames = 0
        self.shutdown_rx_frames = 0
        self.last_tx: dict[str, Any] | None = None
        self.last_rx: dict[str, Any] | None = None
        self.events: deque[dict[str, Any]] = deque(maxlen=MAX_EVENTS)
        self.next_event_id = 1

        self._cached_cli_at = 0.0
        self._cached_chassis: dict[str, Any] = {}
        self._cached_neighbors: list[dict[str, Any]] = []

    def touch_heartbeat(self) -> None:
        with self.lock:
            self.last_heartbeat = time.monotonic()

    def record_frame(self, direction: str, decoded: dict[str, Any] | None, error: str | None = None) -> None:
        ts = round(time.time(), 3)
        with self.lock:
            event_id = self.next_event_id
            self.next_event_id += 1
            if error is not None:
                self.malformed_rx_frames += 1
                self.events.append(
                    {
                        "id": event_id,
                        "ts": ts,
                        "direction": "rx",
                        "kind": "malformed",
                        "error": error,
                    }
                )
                return

            assert decoded is not None
            summary = {
                "ts": ts,
                "src_mac": decoded["src_mac"],
                "dst_mac": decoded["dst_mac"],
                "chassis_id": decoded["chassis_id"],
                "port_id": decoded["port_id"],
                "ttl": decoded["ttl"],
                "port_description": decoded["port_description"],
                "system_name": decoded["system_name"],
                "system_description": decoded["system_description"],
                "frame_len": decoded["frame_len"],
            }
            if direction == "tx":
                self.tx_frames += 1
                self.last_tx = summary
                kind = "tx_shutdown" if decoded["ttl"] == 0 else "tx_lldpdu"
            else:
                self.rx_frames += 1
                if decoded["ttl"] == 0:
                    self.shutdown_rx_frames += 1
                self.last_rx = summary
                kind = "rx_shutdown" if decoded["ttl"] == 0 else "rx_lldpdu"

            self.events.append(
                {
                    "id": event_id,
                    "ts": ts,
                    "direction": direction,
                    "kind": kind,
                    "src_mac": decoded["src_mac"],
                    "system_name": decoded["system_name"],
                    "chassis_id": decoded["chassis_id"],
                    "port_id": decoded["port_id"],
                    "ttl": decoded["ttl"],
                }
            )

    def _query_lldpcli(self) -> tuple[bool, dict[str, Any], list[dict[str, Any]]]:
        with self.cli_lock:
            now = time.monotonic()
            if now - self._cached_cli_at < 0.15 and self._cached_chassis:
                return True, self._cached_chassis, self._cached_neighbors
            try:
                chassis_raw = json.loads(
                    run_lldpcli("show", "chassis", "details", fmt="json", timeout=2.0)
                )
                neighbors_raw = json.loads(
                    run_lldpcli("show", "neighbors", "details", fmt="json", timeout=2.0)
                )
            except (RuntimeError, subprocess.TimeoutExpired, json.JSONDecodeError):
                return False, {}, []
            chassis = parse_lldpcli_chassis(chassis_raw)
            neighbors = parse_lldpcli_neighbors(neighbors_raw)[:32]
            self._cached_cli_at = time.monotonic()
            self._cached_chassis = chassis
            self._cached_neighbors = neighbors
            return True, chassis, neighbors

    def snapshot(self, lldpd_proc: subprocess.Popen[str]) -> dict[str, Any]:
        alive = lldpd_proc.poll() is None
        cli_ok, chassis, neighbors = (
            self._query_lldpcli() if alive and self.lldpd_ready else (False, {}, [])
        )
        with self.lock:
            age_ms = max(0, int((time.monotonic() - self.last_heartbeat) * 1000))
            return {
                "schema_version": 1,
                "protocol": "lldp",
                "boot_id": self.boot_id,
                "runtime_id": self.runtime_id,
                "config_sha256": self.config_sha256,
                "worker_ready_after_bind": self.worker_ready,
                "event_loop_age_ms": age_ms,
                "lldpd": {
                    "ready": bool(alive and self.lldpd_ready and cli_ok),
                    "running": alive,
                    "pid": self.lldpd_pid,
                    "version": LLDPD_VERSION,
                    "receive_only": self.config["receive_only"],
                    "expected_ttl": self.config["tx_interval"] * self.config["tx_hold"],
                    "chassis": chassis,
                    "neighbors": neighbors,
                },
                "interfaces": {
                    "management": self.mgmt_iface,
                    "data": self.data_iface,
                },
                "counters": {
                    "tx_frames": self.tx_frames,
                    "rx_frames": self.rx_frames,
                    "malformed_rx_frames": self.malformed_rx_frames,
                    "shutdown_rx_frames": self.shutdown_rx_frames,
                },
                "last_tx": self.last_tx,
                "last_rx": self.last_rx,
                "recent_events": list(self.events)[-24:],
            }


ETH_P_ALL = 0x0003
LLDP_ETHERTYPE_BYTES = struct.pack("!H", LLDP_ETHERTYPE)


def packet_sniffer_loop(
    data_iface_name: str,
    state: TelemetryState,
    stop_event: threading.Event,
    ready_event: threading.Event,
) -> None:
    # Bind ETH_P_ALL (not ETH_P_LLDP) because Linux AF_PACKET only delivers
    # PACKET_OUTGOING TX frames to ptype_all sockets; filter 0x88CC immediately.
    sock = socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(ETH_P_ALL))
    try:
        sock.bind((data_iface_name, ETH_P_ALL))
        sock.settimeout(0.25)
        ready_event.set()
        while not stop_event.is_set():
            try:
                frame, addr = sock.recvfrom(2048)
            except socket.timeout:
                continue
            except OSError:
                if stop_event.is_set():
                    break
                raise
            if len(frame) < 14 or frame[12:14] != LLDP_ETHERTYPE_BYTES:
                continue
            pkttype = addr[2] if len(addr) >= 3 else 0
            direction = "tx" if pkttype == socket.PACKET_OUTGOING else "rx"
            try:
                decoded = decode_ethernet_frame(frame)
            except LldpWireError as exc:
                if direction == "rx":
                    state.record_frame("rx", None, error=str(exc))
                continue
            state.record_frame(direction, decoded)
    finally:
        sock.close()


class BoundedObserverServer(ThreadingHTTPServer):
    allow_reuse_address = True
    daemon_threads = True

    def __init__(
        self,
        server_address: tuple[str, int],
        state: TelemetryState,
        lldpd_proc: subprocess.Popen[str],
    ) -> None:
        self.state = state
        self.lldpd_proc = lldpd_proc
        self.semaphore = threading.BoundedSemaphore(MAX_OBSERVER_CONCURRENCY)
        super().__init__(server_address, ObserverHandler)

    def process_request(self, request: Any, client_address: Any) -> None:
        if not self.semaphore.acquire(blocking=False):
            try:
                request.settimeout(0.5)
                payload = b'{"error":"observer busy"}'
                request.sendall(
                    b"HTTP/1.1 503 Service Unavailable\r\n"
                    b"Content-Type: application/json; charset=utf-8\r\n"
                    + f"Content-Length: {len(payload)}\r\n".encode("ascii")
                    + b"Connection: close\r\n\r\n"
                    + payload
                )
            except OSError:
                pass
            finally:
                self.shutdown_request(request)
            return
        try:
            super().process_request(request, client_address)
        except Exception:
            self.semaphore.release()
            raise

    def process_request_thread(self, request: Any, client_address: Any) -> None:
        try:
            super().process_request_thread(request, client_address)
        finally:
            self.semaphore.release()


class ObserverHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    timeout = 2.0

    def log_message(self, format: str, *args: Any) -> None:  # noqa: A002
        return

    def _encode_bounded_json(self, body: dict[str, Any]) -> bytes:
        raw = json.dumps(body, ensure_ascii=False).encode("utf-8")
        if len(raw) <= MAX_RESPONSE_BYTES:
            return raw

        trimmed = dict(body)
        trimmed["recent_events"] = []
        raw = json.dumps(trimmed, ensure_ascii=False).encode("utf-8")
        if len(raw) <= MAX_RESPONSE_BYTES:
            return raw

        if isinstance(trimmed.get("lldpd"), dict):
            lldpd_copy = dict(trimmed["lldpd"])
            neighbors = list(lldpd_copy.get("neighbors", []))
            lldpd_copy["neighbors_truncated"] = True
            while len(raw) > MAX_RESPONSE_BYTES and neighbors:
                neighbors = neighbors[: len(neighbors) // 2]
                lldpd_copy["neighbors"] = neighbors
                trimmed["lldpd"] = lldpd_copy
                raw = json.dumps(trimmed, ensure_ascii=False).encode("utf-8")
        if len(raw) > MAX_RESPONSE_BYTES:
            trimmed["last_tx"] = None
            trimmed["last_rx"] = None
            raw = json.dumps(trimmed, ensure_ascii=False).encode("utf-8")
        return raw

    def _send_json(self, status_code: int, body: dict[str, Any]) -> None:
        raw = self._encode_bounded_json(body)
        self.send_response(status_code)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(raw)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(raw)

    def do_GET(self) -> None:  # noqa: N802
        server = self.server
        assert isinstance(server, BoundedObserverServer)
        if self.path != "/v1/status":
            self._send_json(404, {"error": "not found"})
            return
        self._send_json(200, server.state.snapshot(server.lldpd_proc))

    def do_POST(self) -> None:  # noqa: N802
        self._send_json(405, {"error": "read-only observer"})

    def do_PUT(self) -> None:  # noqa: N802
        self._send_json(405, {"error": "read-only observer"})

    def do_DELETE(self) -> None:  # noqa: N802
        self._send_json(405, {"error": "read-only observer"})


def _forward_lldpd_output(proc: subprocess.Popen[str]) -> None:
    assert proc.stderr is not None
    for line in proc.stderr:
        text = line.rstrip()
        if text:
            log("lldpd_stderr", line=text)


def main() -> int:
    parser = argparse.ArgumentParser(description="Protocol Target Lab LLDP Agent supervisor")
    parser.add_argument("--config-json", required=True, help="JSON-encoded LldpConfig")
    args = parser.parse_args()

    try:
        raw_cfg = json.loads(args.config_json)
        config = validate_config(raw_cfg)
    except (json.JSONDecodeError, LldpConfigError) as exc:
        print(f"invalid LLDP config: {exc}", file=sys.stderr, flush=True)
        return 2

    runtime_id = os.environ.get("PLAB_RUNTIME_ID", "").strip()
    if not runtime_id:
        runtime_id = uuid.uuid4().hex
    boot_id = str(uuid.uuid4())
    cfg_hash = config_sha256(config)

    mgmt_iface, data_iface = discover_interfaces(config["agent_mac"])
    RUN_DIR.mkdir(parents=True, exist_ok=True)
    (RUN_DIR / "etc").mkdir(parents=True, exist_ok=True)
    Path(EMPTY_CONF).write_text("", encoding="utf-8")

    # Remove stale socket/pid/lock if tmpfs was reused.
    lock_file = f"{CTL_SOCKET}.lock"
    for stale in (CTL_SOCKET, lock_file, PID_FILE):
        try:
            os.unlink(stale)
        except FileNotFoundError:
            pass
    # Workaround for upstream lldpd (--disable-privsep): lldpd opens
    # `<ctl>.lock` with O_CREAT|O_RDWR mode 0000 and only chmods it inside
    # `#ifdef ENABLE_PRIVSEP`. Under `--cap-drop ALL` (no CAP_DAC_OVERRIDE),
    # subsequent `lldpcli` invocations cannot open a mode-0000 lock file.
    # Pre-creating the lock file with 0600 (and enforcing 0600 once lldpd
    # opens the control socket) lets lldpcli lock it without adding DAC_OVERRIDE.
    # Do NOT remove this workaround unless lldpd fixes non-privsep lock mode.
    fd = os.open(lock_file, os.O_CREAT | os.O_RDWR, 0o600)
    os.close(fd)
    os.chmod(lock_file, 0o600)

    state = TelemetryState(
        boot_id=boot_id,
        runtime_id=runtime_id,
        config=config,
        cfg_hash=cfg_hash,
        mgmt_iface=mgmt_iface,
        data_iface=data_iface,
    )

    stop_event = threading.Event()

    def handle_signal(signum: int, _frame: Any) -> None:
        stop_event.set()

    signal.signal(signal.SIGTERM, handle_signal)
    signal.signal(signal.SIGINT, handle_signal)

    lldpd_cmd = [
        LLDPD_BIN,
        "-d",
        "-k",
        "-S",
        config["system_description"],
        "-I",
        data_iface["name"],
        "-C",
        data_iface["name"],
        "-u",
        CTL_SOCKET,
        "-L",
        LLDPCLI_BIN,
        "-O",
        EMPTY_CONF,
    ]
    if config["receive_only"]:
        lldpd_cmd.append("-r")

    log(
        "lldp_starting",
        data_iface=data_iface["name"],
        agent_mac=config["agent_mac"],
        management_ip=mgmt_iface["ipv4"],
        receive_only=config["receive_only"],
        tx_interval=config["tx_interval"],
        tx_hold=config["tx_hold"],
    )

    lldpd_proc = subprocess.Popen(
        lldpd_cmd,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
    )
    state.lldpd_pid = lldpd_proc.pid

    stderr_thread = threading.Thread(
        target=_forward_lldpd_output,
        args=(lldpd_proc,),
        name="lldpd-stderr",
        daemon=True,
    )
    stderr_thread.start()

    observer: BoundedObserverServer | None = None
    sniffer_thread: threading.Thread | None = None
    try:
        # Wait for lldpd control socket to accept commands.
        deadline = time.monotonic() + 10.0
        while True:
            if stop_event.is_set():
                return 0
            if lldpd_proc.poll() is not None:
                print(
                    f"lldpd exited prematurely with code {lldpd_proc.returncode}",
                    file=sys.stderr,
                    flush=True,
                )
                return 1
            if os.path.exists(CTL_SOCKET):
                if os.path.exists(lock_file):
                    os.chmod(lock_file, 0o600)
                try:
                    run_lldpcli("show", "running-configuration", timeout=2.0)
                    break
                except (RuntimeError, subprocess.TimeoutExpired):
                    pass
            if time.monotonic() >= deadline:
                print("timed out waiting for lldpd control socket", file=sys.stderr, flush=True)
                return 1
            time.sleep(0.1)

        configure_lldpd(config, data_iface["name"])
        state.lldpd_ready = True

        # Start passive AF_PACKET sniffer only after lldpd configuration is applied so
        # pre-configuration default frames never pollute TX counters or event history.
        sniffer_ready = threading.Event()
        sniffer_thread = threading.Thread(
            target=packet_sniffer_loop,
            args=(data_iface["name"], state, stop_event, sniffer_ready),
            name="lldp-sniffer",
            daemon=True,
        )
        sniffer_thread.start()
        if not sniffer_ready.wait(timeout=3.0):
            print("failed to bind AF_PACKET sniffer on data interface", file=sys.stderr, flush=True)
            return 1

        if not config["receive_only"]:
            run_lldpcli("update", timeout=4.0)

        observer = BoundedObserverServer((mgmt_iface["ipv4"], OBSERVER_PORT), state, lldpd_proc)
        observer_thread = threading.Thread(
            target=observer.serve_forever,
            kwargs={"poll_interval": 0.25},
            name="lldp-observer",
            daemon=True,
        )
        observer_thread.start()
        state.worker_ready = True
        state.touch_heartbeat()

        log(
            "lldp_ready",
            lldpd_pid=lldpd_proc.pid,
            observer=f"{mgmt_iface['ipv4']}:{OBSERVER_PORT}",
            system_name=config["system_name"],
            port_description=config["port_description"],
            ttl=config["tx_interval"] * config["tx_hold"],
            receive_only=config["receive_only"],
        )

        while not stop_event.is_set():
            state.touch_heartbeat()
            rc = lldpd_proc.poll()
            if rc is not None:
                print(
                    f"lldpd exited unexpectedly with code {rc}",
                    file=sys.stderr,
                    flush=True,
                )
                return 1
            if not sniffer_thread.is_alive():
                print("lldp passive AF_PACKET sniffer thread exited unexpectedly", file=sys.stderr, flush=True)
                return 1
            if not observer_thread.is_alive():
                print("lldp management observer thread exited unexpectedly", file=sys.stderr, flush=True)
                return 1
            stop_event.wait(0.15)

        log("lldp_stopping", lldpd_pid=lldpd_proc.pid)
        return 0
    finally:
        stop_event.set()
        if observer is not None:
            observer.shutdown()
            observer.server_close()
        if lldpd_proc.poll() is None:
            lldpd_proc.terminate()
            try:
                lldpd_proc.wait(timeout=5.0)
            except subprocess.TimeoutExpired:
                lldpd_proc.kill()
                lldpd_proc.wait(timeout=2.0)
        if sniffer_thread is not None:
            sniffer_thread.join(timeout=2.0)
        log("lldp_stopped")


if __name__ == "__main__":
    raise SystemExit(main())
