"""Shared BIRD 2 RIPv1/RIPv2 runtime supervisor with passive AF_PACKET and management observer."""

from __future__ import annotations

import argparse
from collections import deque
import fcntl
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import ipaddress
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

from rip_wire import (
    BIRD_VERSION,
    CMD_REQUEST,
    CMD_RESPONSE,
    RIP_PORT,
    RipConfigError,
    RipWireError,
    config_sha256,
    decode_rip_ethernet_frame,
    parse_bird_protocols,
    parse_bird_rip_neighbors,
    parse_bird_routes,
    query_bird_ctl,
    render_bird_conf,
    subnet_gateway_ip,
    validate_config,
)

RUN_DIR = Path("/run/protocol-target-lab")
CONF_FILE = str(RUN_DIR / "bird.conf")
CTL_FILE = str(RUN_DIR / "bird.ctl")
PID_FILE = str(RUN_DIR / "bird.pid")
BIRD_BIN = "/usr/local/sbin/bird"

MAX_EVENTS = 64
MAX_ROUTES = 256
MAX_RESPONSE_BYTES = 65536
MAX_OBSERVER_CONCURRENCY = 8
SIOCGIFADDR = 0x8915
ETH_P_ALL = 0x0003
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


def discover_interfaces(router_ip: str) -> tuple[dict[str, Any], dict[str, Any]]:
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

        ipv4 = _iface_ipv4(name)
        info: dict[str, Any] = {
            "name": name,
            "ifindex": ifindex,
            "iflink": iflink,
            "mac": mac,
            "mtu": mtu,
        }
        if ipv4:
            info["ipv4"] = ipv4

        if ipv4 == router_ip:
            if data_iface is not None:
                raise RuntimeError(f"duplicate data interface matching router_ip {router_ip}")
            data_iface = info
        elif ipv4 and not ipv4.startswith("127."):
            mgmt_candidates.append(info)

    if data_iface is None:
        raise RuntimeError(f"data interface with router_ip {router_ip} not found")
    if len(mgmt_candidates) != 1:
        raise RuntimeError(
            f"expected exactly 1 management interface with IPv4, found {len(mgmt_candidates)}"
        )
    return mgmt_candidates[0], data_iface


def udp_port_listening(port: int) -> bool:
    port_hex = f"{port:04X}"
    try:
        lines = Path("/proc/net/udp").read_text(encoding="utf-8").splitlines()[1:]
    except OSError:
        return False
    for line in lines:
        cols = line.split()
        if len(cols) < 4:
            continue
        local = cols[1]
        if ":" in local and local.rsplit(":", 1)[1].upper() == port_hex:
            return True
    return False


def _bird_rip_up(ctl_path: str) -> bool:
    try:
        lines = query_bird_ctl(ctl_path, "show protocols", timeout=1.0)
        protos = parse_bird_protocols(lines)
        rip_info = protos.get("rip_lab")
        return bool(rip_info and rip_info.get("state") == "up")
    except (OSError, RuntimeError):
        return False


class TelemetryState:
    def __init__(
        self,
        *,
        rip_version: int,
        boot_id: str,
        runtime_id: str,
        config: dict[str, Any],
        cfg_hash: str,
        mgmt_iface: dict[str, Any],
        data_iface: dict[str, Any],
    ) -> None:
        self.rip_version = rip_version
        self.boot_id = boot_id
        self.runtime_id = runtime_id
        self.config = config
        self.config_sha256 = cfg_hash
        self.mgmt_iface = mgmt_iface
        self.data_iface = data_iface
        self.gateway_ip = str(
            subnet_gateway_ip(ipaddress.IPv4Network(config["subnet_cidr"], strict=True))
        )

        self.lock = threading.Lock()
        self.ctl_lock = threading.Lock()
        self.last_heartbeat = time.monotonic()
        self.worker_ready = False
        self.bird_pid: int | None = None
        self.bird_ready = False

        self.counters: dict[str, int] = {
            "tx_request": 0,
            "tx_response": 0,
            "rx_request": 0,
            "rx_response": 0,
            "malformed": 0,
        }
        self.last_packet: dict[str, Any] | None = None
        self.events: deque[dict[str, Any]] = deque(maxlen=MAX_EVENTS)
        self.next_event_id = 1

    def touch_heartbeat(self) -> None:
        with self.lock:
            self.last_heartbeat = time.monotonic()

    def record_packet(
        self,
        direction: str,
        decoded: dict[str, Any] | None,
        error: str | None = None,
    ) -> None:
        ts = round(time.time(), 3)
        with self.lock:
            event_id = self.next_event_id
            self.next_event_id += 1
            if error is not None:
                self.counters["malformed"] += 1
                self.events.append(
                    {
                        "id": event_id,
                        "ts": ts,
                        "direction": direction,
                        "kind": "malformed",
                        "error": error,
                    }
                )
                return

            assert decoded is not None
            cmd = decoded["command"]
            if cmd == CMD_REQUEST:
                key = "tx_request" if direction == "tx" else "rx_request"
            elif cmd == CMD_RESPONSE:
                key = "tx_response" if direction == "tx" else "rx_response"
            else:
                key = "malformed"
            self.counters[key] += 1

            entries = decoded.get("entries", [])
            summary = {
                "ts": ts,
                "direction": direction,
                "command": decoded["command_name"],
                "version": decoded["version"],
                "auth_present": bool(decoded.get("auth_present")),
                "auth_type": decoded.get("auth_type"),
                "src_ip": decoded.get("src_ip"),
                "dst_ip": decoded.get("dst_ip"),
                "src_port": decoded.get("src_port"),
                "dst_port": decoded.get("dst_port"),
                "route_count": len(entries),
                "prefixes": [e.get("prefix") for e in entries[:8]],
            }
            self.last_packet = summary
            self.events.append({"id": event_id, **summary})

    def _query_bird_live(self) -> tuple[bool, list[dict[str, Any]], list[dict[str, Any]]]:
        with self.ctl_lock:
            try:
                proto_lines = query_bird_ctl(CTL_FILE, "show protocols", timeout=1.0)
                protos = parse_bird_protocols(proto_lines)
                rip_up = bool(protos.get("rip_lab", {}).get("state") == "up")
                route_lines = query_bird_ctl(CTL_FILE, "show route", timeout=1.0)
                routes = parse_bird_routes(route_lines)[:MAX_ROUTES]
                nbr_lines = query_bird_ctl(CTL_FILE, "show rip neighbors", timeout=1.0)
                neighbors = parse_bird_rip_neighbors(nbr_lines)[:64]
                return rip_up, routes, neighbors
            except (OSError, RuntimeError):
                return False, [], []

    def snapshot(self, bird_proc: subprocess.Popen[str]) -> dict[str, Any]:
        alive = bird_proc.poll() is None
        rip_up, routes, neighbors = self._query_bird_live() if alive else (False, [], [])
        bound = alive and self.bird_ready and rip_up and udp_port_listening(RIP_PORT)
        with self.lock:
            age_ms = max(0, int((time.monotonic() - self.last_heartbeat) * 1000))
            bird_info: dict[str, Any] = {
                "ready": bool(bound),
                "running": alive,
                "pid": self.bird_pid,
                "version": BIRD_VERSION,
                "rip_version": self.rip_version,
                "router_id": self.config["router_id"],
                "subnet_cidr": self.config["subnet_cidr"],
                "router_ip": self.config["router_ip"],
                "peer_ip": self.config["peer_ip"],
                "gateway_ip": self.gateway_ip,
                "update_time": self.config["update_time"],
                "timeout_time": self.config["timeout_time"],
                "advertised_routes": list(self.config["advertised_routes"]),
                "routes": routes,
                "neighbors": neighbors,
            }
            if self.rip_version == 2:
                # Never expose auth_password in observer snapshots.
                bird_info["auth_mode"] = self.config["auth_mode"]
            return {
                "schema_version": 1,
                "protocol": "rip",
                "rip_version": self.rip_version,
                "boot_id": self.boot_id,
                "runtime_id": self.runtime_id,
                "config_sha256": self.config_sha256,
                "worker_ready_after_bind": self.worker_ready,
                "event_loop_age_ms": age_ms,
                "bird": bird_info,
                "interfaces": {
                    "management": self.mgmt_iface,
                    "data": self.data_iface,
                },
                "counters": dict(self.counters),
                "last_packet": self.last_packet,
                "recent_events": list(self.events)[-24:],
            }


def packet_sniffer_loop(
    data_iface_name: str,
    state: TelemetryState,
    stop_event: threading.Event,
    ready_event: threading.Event,
) -> None:
    # Bind ETH_P_ALL so Linux AF_PACKET captures both incoming RIP packets and
    # PACKET_OUTGOING BIRD announcements/replies on the isolated data interface.
    sock = socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(ETH_P_ALL))
    try:
        sock.bind((data_iface_name, ETH_P_ALL))
        sock.settimeout(0.25)
        ready_event.set()
        while not stop_event.is_set():
            try:
                frame, addr = sock.recvfrom(4096)
            except socket.timeout:
                continue
            except OSError:
                if stop_event.is_set():
                    break
                raise
            pkttype = addr[2] if len(addr) >= 3 else 0
            direction = "tx" if pkttype == socket.PACKET_OUTGOING else "rx"
            try:
                decoded = decode_rip_ethernet_frame(frame)
            except RipWireError as exc:
                if direction == "rx":
                    state.record_packet("rx", None, error=str(exc))
                continue
            if decoded is None:
                continue
            state.record_packet(direction, decoded)
    finally:
        sock.close()


class BoundedObserverServer(ThreadingHTTPServer):
    allow_reuse_address = True
    daemon_threads = True

    def __init__(
        self,
        server_address: tuple[str, int],
        state: TelemetryState,
        bird_proc: subprocess.Popen[str],
    ) -> None:
        self.state = state
        self.bird_proc = bird_proc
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

        if isinstance(trimmed.get("bird"), dict):
            bird_copy = dict(trimmed["bird"])
            routes = list(bird_copy.get("routes", []))
            bird_copy["routes_truncated"] = True
            while len(raw) > MAX_RESPONSE_BYTES and routes:
                routes = routes[: len(routes) // 2]
                bird_copy["routes"] = routes
                trimmed["bird"] = bird_copy
                raw = json.dumps(trimmed, ensure_ascii=False).encode("utf-8")
        if len(raw) > MAX_RESPONSE_BYTES:
            trimmed["last_packet"] = None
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
        self._send_json(200, server.state.snapshot(server.bird_proc))

    def do_POST(self) -> None:  # noqa: N802
        self._send_json(405, {"error": "read-only observer"})

    def do_PUT(self) -> None:  # noqa: N802
        self._send_json(405, {"error": "read-only observer"})

    def do_DELETE(self) -> None:  # noqa: N802
        self._send_json(405, {"error": "read-only observer"})


def _forward_bird_output(proc: subprocess.Popen[str], secret: str | None) -> None:
    assert proc.stderr is not None
    for line in proc.stderr:
        text = line.rstrip()
        if not text:
            continue
        if secret and secret in text:
            text = text.replace(secret, "[REDACTED]")
        log("bird_stderr", line=text)


def run_rip_server(*, rip_version: int, observer_port: int) -> int:
    parser = argparse.ArgumentParser(description=f"Protocol Target Lab RIPv{rip_version} Router supervisor")
    parser.add_argument("--config-json", required=True, help="JSON-encoded RIP config")
    args = parser.parse_args()

    try:
        raw_cfg = json.loads(args.config_json)
        config = validate_config(raw_cfg, rip_version)
    except (json.JSONDecodeError, RipConfigError) as exc:
        print(f"invalid RIPv{rip_version} config: {exc}", file=sys.stderr, flush=True)
        return 2

    runtime_id = os.environ.get("PLAB_RUNTIME_ID", "").strip()
    if not runtime_id:
        runtime_id = uuid.uuid4().hex
    boot_id = str(uuid.uuid4())
    cfg_hash = config_sha256(config, rip_version)

    mgmt_iface, data_iface = discover_interfaces(config["router_ip"])
    RUN_DIR.mkdir(parents=True, exist_ok=True)
    for stale in (CONF_FILE, CTL_FILE, PID_FILE):
        try:
            os.unlink(stale)
        except FileNotFoundError:
            pass

    conf_text = render_bird_conf(config, rip_version, data_iface["name"])
    fd = os.open(CONF_FILE, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    try:
        os.write(fd, conf_text.encode("utf-8"))
    finally:
        os.close(fd)

    state = TelemetryState(
        rip_version=rip_version,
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

    bird_cmd = [
        BIRD_BIN,
        "-f",
        "-c",
        CONF_FILE,
        "-s",
        CTL_FILE,
        "-P",
        PID_FILE,
    ]

    start_fields: dict[str, Any] = {
        "rip_version": rip_version,
        "data_iface": data_iface["name"],
        "router_ip": config["router_ip"],
        "peer_ip": config["peer_ip"],
        "router_id": config["router_id"],
        "subnet_cidr": config["subnet_cidr"],
        "update_time": config["update_time"],
        "timeout_time": config["timeout_time"],
        "advertised_routes": config["advertised_routes"],
        "management_ip": mgmt_iface["ipv4"],
    }
    if rip_version == 2:
        start_fields["auth_mode"] = config["auth_mode"]
    log("rip_starting", **start_fields)

    bird_proc = subprocess.Popen(
        bird_cmd,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
    )
    state.bird_pid = bird_proc.pid

    secret = config.get("auth_password") if (rip_version == 2 and config.get("auth_mode") == "plaintext") else None
    stderr_thread = threading.Thread(
        target=_forward_bird_output,
        args=(bird_proc, secret),
        name="bird-stderr",
        daemon=True,
    )
    stderr_thread.start()

    observer: BoundedObserverServer | None = None
    sniffer_thread: threading.Thread | None = None
    try:
        deadline = time.monotonic() + 10.0
        while True:
            if stop_event.is_set():
                return 0
            if bird_proc.poll() is not None:
                print(
                    f"bird exited prematurely with code {bird_proc.returncode}",
                    file=sys.stderr,
                    flush=True,
                )
                return 1
            if Path(CTL_FILE).exists() and udp_port_listening(RIP_PORT) and _bird_rip_up(CTL_FILE):
                break
            if time.monotonic() >= deadline:
                print("timed out waiting for bird RIP protocol up and UDP/520 bind", file=sys.stderr, flush=True)
                return 1
            time.sleep(0.05)

        state.bird_ready = True

        sniffer_ready = threading.Event()
        sniffer_thread = threading.Thread(
            target=packet_sniffer_loop,
            args=(data_iface["name"], state, stop_event, sniffer_ready),
            name="rip-sniffer",
            daemon=True,
        )
        sniffer_thread.start()
        if not sniffer_ready.wait(timeout=3.0):
            print("failed to bind AF_PACKET sniffer on data interface", file=sys.stderr, flush=True)
            return 1

        observer = BoundedObserverServer((mgmt_iface["ipv4"], observer_port), state, bird_proc)
        observer_thread = threading.Thread(
            target=observer.serve_forever,
            kwargs={"poll_interval": 0.25},
            name="rip-observer",
            daemon=True,
        )
        observer_thread.start()
        state.worker_ready = True
        state.touch_heartbeat()

        ready_fields: dict[str, Any] = {
            "rip_version": rip_version,
            "bird_pid": bird_proc.pid,
            "observer": f"{mgmt_iface['ipv4']}:{observer_port}",
            "subnet_cidr": config["subnet_cidr"],
            "router_ip": config["router_ip"],
            "router_id": config["router_id"],
            "advertised_routes": config["advertised_routes"],
        }
        if rip_version == 2:
            ready_fields["auth_mode"] = config["auth_mode"]
        log("rip_ready", **ready_fields)

        while not stop_event.is_set():
            state.touch_heartbeat()
            rc = bird_proc.poll()
            if rc is not None:
                print(f"bird exited unexpectedly with code {rc}", file=sys.stderr, flush=True)
                return 1
            if not sniffer_thread.is_alive():
                print("rip passive AF_PACKET sniffer thread exited unexpectedly", file=sys.stderr, flush=True)
                return 1
            if not observer_thread.is_alive():
                print("rip management observer thread exited unexpectedly", file=sys.stderr, flush=True)
                return 1
            stop_event.wait(0.15)

        log("rip_stopping", bird_pid=bird_proc.pid)
        return 0
    finally:
        stop_event.set()
        if observer is not None:
            observer.shutdown()
            observer.server_close()
        if bird_proc.poll() is None:
            bird_proc.terminate()
            try:
                bird_proc.wait(timeout=5.0)
            except subprocess.TimeoutExpired:
                bird_proc.kill()
                bird_proc.wait(timeout=2.0)
        if sniffer_thread is not None:
            sniffer_thread.join(timeout=2.0)
        log("rip_stopped")
