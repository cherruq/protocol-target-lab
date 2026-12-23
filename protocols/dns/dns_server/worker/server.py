#!/usr/bin/env python3
"""Persistent real dnsmasq behind enabled UDP/TCP/TLS listeners, or explicit byte-exact lab fixtures."""
import argparse
import ipaddress
import json
import signal
import socket
import socketserver
import ssl
import subprocess
import sys
import threading
import time

from dns_wire import tls_file, validate_config
from legacy_fixtures import selected_fixtures

PRINT_LOCK = threading.Lock()
STOPPING = threading.Event()
PRIVATE_DNSMASQ_PORT_BASE = 28353
PRIVATE_DNSMASQ_PORT_SPAN = 100


def emit(event, **fields):
    with PRINT_LOCK:
        print(json.dumps(dict(event=event, time_ns=time.time_ns(), **fields), separators=(",", ":")), flush=True)


def server_context():
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.minimum_version = ssl.TLSVersion.TLSv1_2
    context.load_cert_chain(tls_file("lab.crt"), tls_file("lab.key"))
    return context


def choose_dnsmasq_port(avoid):
    # Private loopback port for internal dnsmasq under host networking.
    # Isolated from existing role loopback ports (18081 RTP, 18082 RTCP, 28897 MQTT-SN).
    for candidate in range(PRIVATE_DNSMASQ_PORT_BASE, PRIVATE_DNSMASQ_PORT_BASE + PRIVATE_DNSMASQ_PORT_SPAN):
        if candidate in avoid:
            continue
        try:
            with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as udp_sock, \
                 socket.socket(socket.AF_INET, socket.SOCK_STREAM) as tcp_sock:
                udp_sock.bind(("127.0.0.1", candidate))
                tcp_sock.bind(("127.0.0.1", candidate))
            return candidate
        except OSError:
            continue
    raise OSError("no available private loopback port for internal dnsmasq")


def wait_for_dnsmasq(child, port, timeout=3.0):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if STOPPING.is_set():
            return
        if child.poll() is not None:
            raise OSError(f"dnsmasq exited during startup (code {child.returncode})")
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=0.2):
                return
        except OSError:
            time.sleep(0.02)
    raise OSError("timed out waiting for internal dnsmasq readiness")


def read_frame(stream):
    data = bytearray()
    expected = 2
    deadline = time.monotonic() + 5
    while len(data) < expected:
        if STOPPING.is_set() or time.monotonic() >= deadline:
            raise TimeoutError("DNS request frame deadline")
        stream.settimeout(min(0.2, max(0.001, deadline - time.monotonic())))
        try:
            part = stream.recv(expected - len(data))
        except TimeoutError:
            continue
        if not part:
            if not data:
                return None
            raise ValueError("incomplete DNS request frame")
        data.extend(part)
        if len(data) == 2:
            expected = 2 + int.from_bytes(data, "big")
    return bytes(data)


class BoundedThreads(socketserver.ThreadingMixIn):
    daemon_threads = True
    block_on_close = False

    def process_request(self, request, address):
        if not self.slots.acquire(False):
            self.shutdown_request(request)
            emit("connection_rejected", reason="64 active requests", peer=address)
            return
        try:
            super().process_request(request, address)
        except BaseException:
            self.slots.release()
            raise

    def process_request_thread(self, request, address):
        try:
            super().process_request_thread(request, address)
        finally:
            self.slots.release()


class StreamServer(BoundedThreads, socketserver.TCPServer):
    allow_reuse_address = True
    request_queue_size = 16

    def __init__(self, address, config, context=None, proxy_port=None):
        self.slots = threading.BoundedSemaphore(64)
        self.context = context
        self.proxy_port = proxy_port
        self.fixtures = {} if proxy_port is not None else {f.trigger: f for f in selected_fixtures(config, "TCP")}
        self.clients = set()
        self.clients_lock = threading.Lock()
        super().__init__(address, StreamHandler)

    def add_client(self, sock):
        with self.clients_lock:
            self.clients.add(sock)

    def remove_client(self, sock):
        with self.clients_lock:
            self.clients.discard(sock)

    def close_clients(self):
        with self.clients_lock:
            clients = list(self.clients)
        for sock in clients:
            try:
                sock.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
            sock.close()

    def handle_error(self, request, address):
        emit("connection_error", peer=address, error="connection closed or invalid request")


class DatagramServer(BoundedThreads, socketserver.UDPServer):
    allow_reuse_address = True
    max_packet_size = 65535

    def __init__(self, address, config, proxy_port=None):
        self.slots = threading.BoundedSemaphore(64)
        self.proxy_port = proxy_port
        self.fixtures = {} if proxy_port is not None else {f.trigger: f for f in selected_fixtures(config, "UDP")}
        super().__init__(address, DatagramHandler)

    def handle_error(self, request, address):
        emit("datagram_error", peer=address)


class DatagramHandler(socketserver.BaseRequestHandler):
    def handle(self):
        request, sock = self.request
        if self.server.proxy_port is not None:
            with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as upstream:
                upstream.settimeout(2)
                upstream.connect(("127.0.0.1", self.server.proxy_port))
                upstream.send(request)
                try:
                    response = upstream.recv(65535)
                except TimeoutError:
                    return
            sock.sendto(response, self.client_address)
            return
        fixture = self.server.fixtures.get(request)
        emit("fixture_request", transport="UDP", peer=self.client_address,
             fixture=fixture.id if fixture else None, request_hex=request[:128].hex(), request_length=len(request))
        if fixture is None:
            return
        for delay, payload in fixture.frames:
            if STOPPING.wait(delay):
                return
            sock.sendto(payload, self.client_address)
            emit("fixture_send", transport="UDP", fixture=fixture.id, bytes=len(payload), hex=payload[:128].hex())


class StreamHandler(socketserver.BaseRequestHandler):
    def handle(self):
        server = self.server
        stream = self.request
        server.add_client(stream)
        stream.settimeout(3)
        try:
            if server.context is not None:
                wrapped = server.context.wrap_socket(stream, server_side=True)
                server.remove_client(stream)
                stream = wrapped
                server.add_client(stream)
            if server.proxy_port is not None:
                return self.proxy(stream, server.proxy_port)
            while not STOPPING.is_set():
                request = read_frame(stream)
                if request is None:
                    return
                fixture = server.fixtures.get(request)
                emit("fixture_request", transport="TLS" if server.context else "TCP", peer=self.client_address,
                     fixture=fixture.id if fixture else None, request_hex=request[:128].hex(), request_length=len(request))
                if fixture is None:
                    return
                stream.settimeout(3)
                for delay, payload in fixture.frames:
                    if STOPPING.wait(delay):
                        return
                    if payload:
                        stream.sendall(payload)
                        emit("fixture_send", transport="TLS" if server.context else "TCP", fixture=fixture.id, bytes=len(payload), hex=payload[:128].hex())
                if fixture.close:
                    return
        except (OSError, ValueError) as exc:
            emit("connection_error", peer=self.client_address, error=str(exc)[:512])
        finally:
            server.remove_client(stream)
            stream.close()

    def proxy(self, stream, port):
        with socket.create_connection(("127.0.0.1", port), timeout=3) as upstream:
            self.server.add_client(upstream)
            try:
                while not STOPPING.is_set():
                    request = read_frame(stream)
                    if request is None:
                        return
                    upstream.settimeout(3)
                    upstream.sendall(request)
                    response = read_frame(upstream)
                    if response is None:
                        raise ValueError("dnsmasq closed before a response")
                    stream.settimeout(3)
                    stream.sendall(response)
                    if self.server.context is not None:
                        emit("tls_proxy_response", request_length=len(request), response_length=len(response))
            finally:
                self.server.remove_client(upstream)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--config-json", required=True)
    parser.add_argument("--internal-port", type=int, default=None)
    parser.add_argument("--internal-tls-port", type=int, default=None)
    parser.add_argument("--internal-bind", default=None)
    parser.add_argument("--dnsmasq-port", type=int, default=None)
    parser.add_argument("--dnsmasq", default="/usr/local/sbin/dnsmasq")
    args = parser.parse_args()
    servers = []
    started_servers = []
    child = None
    exit_code = 0
    STOPPING.clear()

    def stop(*_):
        STOPPING.set()

    signal.signal(signal.SIGTERM, stop)
    signal.signal(signal.SIGINT, stop)
    try:
        config = validate_config(json.loads(args.config_json))
        internal_bind = config["bind_ip"] if args.internal_bind is None else args.internal_bind
        internal_port = config["port"] if args.internal_port is None else args.internal_port
        internal_tls_port = config["tls_port"] if args.internal_tls_port is None else args.internal_tls_port
        ipaddress.IPv4Address(internal_bind)
        if not 1 <= internal_port <= 65535 or not 1 <= internal_tls_port <= 65535 or (
            config["tls_enabled"] and config["tcp_enabled"] and internal_port == internal_tls_port
        ):
            raise ValueError("internal DNS TCP and TLS ports must be distinct valid ports")
        context = server_context() if config["tls_enabled"] else None
        dnsmasq_port = None
        if config["response_profile"] == "standard":
            if args.dnsmasq_port is not None:
                if not 1 <= args.dnsmasq_port <= 65535:
                    raise ValueError("dnsmasq-port: expected 1..65535")
                dnsmasq_port = args.dnsmasq_port
            else:
                dnsmasq_port = choose_dnsmasq_port({internal_port, internal_tls_port})
            # Run real unmodified dnsmasq strictly on loopback so host-network mode
            # exposes only the configured UDP/TCP/TLS listeners and never opens disabled transports.
            command = [
                args.dnsmasq,
                "--conf-file=/dev/null",
                "--keep-in-foreground",
                f"--port={dnsmasq_port}",
                "--listen-address=127.0.0.1",
                "--bind-interfaces",
                "--no-resolv",
                "--no-hosts",
                "--local=/#/",
                "--cache-size=0",
                "--log-queries=extra",
                "--log-facility=-",
                "--pid-file=",
                "--edns-packet-max=1232",
            ]
            command += ["--host-record={name},{value},{ttl}".format(**r) for r in config["records"]]
            child = subprocess.Popen(command)
            wait_for_dnsmasq(child, dnsmasq_port)
        if config["udp_enabled"]:
            servers.append(DatagramServer((internal_bind, internal_port), config, proxy_port=dnsmasq_port))
        if config["tcp_enabled"]:
            servers.append(StreamServer((internal_bind, internal_port), config, context=None, proxy_port=dnsmasq_port))
        if context is not None:
            servers.append(StreamServer((internal_bind, internal_tls_port), config, context=context, proxy_port=dnsmasq_port))
        for server in servers:
            threading.Thread(target=server.serve_forever, kwargs={"poll_interval": 0.1}, daemon=True).start()
            started_servers.append(server)
        emit("ready", response_profile=config["response_profile"], fixture_set=config["fixture_set"],
             udp_enabled=config["udp_enabled"], tcp_enabled=config["tcp_enabled"], tls_enabled=config["tls_enabled"],
             internal_bind=internal_bind, internal_port=internal_port, internal_tls_port=internal_tls_port,
             dnsmasq_port=dnsmasq_port)
        while not STOPPING.wait(0.1):
            if child is not None and child.poll() is not None:
                emit("dnsmasq_exit", returncode=child.returncode)
                exit_code = 1
                break
    except (ValueError, TypeError, OSError) as exc:
        emit("configuration_error", error=str(exc)[:1024])
        exit_code = 2
    finally:
        STOPPING.set()
        for server in servers:
            if isinstance(server, StreamServer):
                server.close_clients()
            if server in started_servers:
                server.shutdown()
            server.server_close()
        if child is not None and child.poll() is None:
            child.terminate()
            try:
                child.wait(3)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()
        emit("stopped")
    return exit_code


if __name__ == "__main__":
    sys.exit(main())
