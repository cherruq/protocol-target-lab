#!/usr/bin/env python3
"""Bounded SOAP 1.1/1.2 + WSDL 1.1 HTTP/HTTPS server worker."""
from __future__ import annotations

import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import signal
import socket
import ssl
import sys
import threading
import time
from urllib.parse import parse_qs, urlsplit

from soap_protocol import (
    handle_soap_post,
    render_wsdl,
    tls_file,
    validate_config,
    validate_host_header,
)

PREVIEW_BYTES = 256
ALLOWED_METHODS = ("GET", "POST", "OPTIONS")
ALLOW_HEADER = ", ".join(ALLOWED_METHODS)
PRINT_LOCK = threading.Lock()


def emit(event: str, **fields: object) -> None:
    with PRINT_LOCK:
        print(
            json.dumps({"time_ns": time.time_ns(), "event": event, **fields}, ensure_ascii=False),
            flush=True,
        )


def body_fields(body: bytes) -> dict[str, object]:
    return {
        "body_length": len(body),
        "body_preview_hex": body[:PREVIEW_BYTES].hex(),
        "body_truncated": len(body) > PREVIEW_BYTES,
    }


def make_tls_context() -> ssl.SSLContext:
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.minimum_version = ssl.TLSVersion.TLSv1_2
    context.load_cert_chain(certfile=str(tls_file("lab.crt")), keyfile=str(tls_file("lab.key")))
    return context


class SoapHttpServer(ThreadingHTTPServer):
    allow_reuse_address = True
    daemon_threads = True
    block_on_close = False
    request_queue_size = 32

    def __init__(
        self,
        address: tuple[str, int],
        config: dict[str, object],
        slots: threading.BoundedSemaphore,
        tls: ssl.SSLContext | None = None,
    ) -> None:
        self.soap_config = config
        self.slots = slots
        self.tls = tls
        self.connections: set[socket.socket] = set()
        self.connection_lock = threading.Lock()
        super().__init__(address, SoapRequestHandler)

    def get_request(self) -> tuple[socket.socket, tuple[str, int]]:
        connection, peer = super().get_request()
        connection.settimeout(5)
        with self.connection_lock:
            self.connections.add(connection)
        return connection, peer

    def process_request(self, request: socket.socket, client_address: tuple[str, int]) -> None:
        # Brief bounded wait (50ms) absorbs the finish_request/release window on rapid
        # sequential requests when max_connections=1 without blocking under real floods.
        if not self.slots.acquire(timeout=0.05):
            emit("connection_rejected", reason="connection_limit", peer=client_address)
            try:
                if self.tls is None:
                    request.sendall(
                        b"HTTP/1.1 503 Service Unavailable\r\n"
                        b"Content-Type: text/plain; charset=utf-8\r\n"
                        b"Content-Length: 27\r\n"
                        b"Connection: close\r\n\r\n"
                        b"Connection limit exceeded.\n"
                    )
            finally:
                self.shutdown_request(request)
            return
        try:
            super().process_request(request, client_address)
        except BaseException:
            self.slots.release()
            raise

    def process_request_thread(self, request: socket.socket, client_address: tuple[str, int]) -> None:
        original = request
        try:
            if self.tls is not None:
                wrapped = self.tls.wrap_socket(
                    request, server_side=True, do_handshake_on_connect=False
                )
                with self.connection_lock:
                    self.connections.discard(original)
                    self.connections.add(wrapped)
                request = wrapped
                wrapped.do_handshake()
                cipher = wrapped.cipher()
                emit(
                    "tls_connection",
                    peer=client_address,
                    version=wrapped.version(),
                    cipher=cipher[0] if cipher else None,
                )
            super().process_request_thread(request, client_address)
        except (OSError, ssl.SSLError) as exc:
            emit("connection_error", peer=client_address, reason=str(exc)[:256])
        finally:
            self.shutdown_request(request)
            self.slots.release()

    def shutdown_request(self, request: socket.socket) -> None:
        with self.connection_lock:
            self.connections.discard(request)
        super().shutdown_request(request)

    def close_connections(self) -> None:
        with self.connection_lock:
            connections = list(self.connections)
        for connection in connections:
            try:
                connection.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
            connection.close()

    def handle_error(self, request: socket.socket, client_address: tuple[str, int]) -> None:
        emit("connection_error", peer=client_address, reason="connection_closed_or_invalid_request")


class SoapRequestHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server_version = "ProtocolTargetLabSOAP/0.1.0"
    sys_version = ""

    def log_message(self, format: str, *args: object) -> None:
        pass

    def _send_bytes(
        self,
        status: int,
        content_type: str,
        body: bytes,
        extra_headers: dict[str, str] | None = None,
    ) -> None:
        self.close_connection = True
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        if extra_headers:
            for key, value in extra_headers.items():
                self.send_header(key, value)
        self.end_headers()
        if getattr(self, "command", "") != "HEAD":
            self.wfile.write(body)

    def _send_method_not_allowed(self) -> None:
        method = getattr(self, "command", "")
        emit(
            "request_rejected",
            status=405,
            reason="method_not_allowed",
            method=method[:64],
            path=getattr(self, "path", "")[:2048],
            peer=self.client_address,
        )
        self._send_bytes(
            405,
            "text/plain; charset=utf-8",
            b"Method not allowed; use GET ?wsdl, POST, or OPTIONS\n",
            extra_headers={"Allow": ALLOW_HEADER},
        )

    def send_error(self, code: int, message: str | None = None, explain: str | None = None) -> None:
        if code == 501 and (message or "").startswith("Unsupported method"):
            self._send_method_not_allowed()
            return
        reason = (message or self.responses.get(code, ("Error",))[0])[:256]
        emit(
            "request_rejected",
            status=code,
            reason=reason,
            method=getattr(self, "command", "")[:64],
            peer=self.client_address,
        )
        self._send_bytes(code, "text/plain; charset=utf-8", (reason + "\n").encode("utf-8"))

    def _validate_post_length(self, max_body_bytes: int) -> int | None:
        if self.headers.get("Transfer-Encoding") is not None:
            emit("request_rejected", status=501, reason="chunked_unsupported", peer=self.client_address)
            self._send_bytes(
                501,
                "text/plain; charset=utf-8",
                b"Chunked request bodies are not supported\n",
            )
            return None
        lengths = self.headers.get_all("Content-Length", [])
        if len(lengths) > 1 or (lengths and (not lengths[0].isascii() or not lengths[0].isdigit())):
            emit("request_rejected", status=400, reason="invalid_content_length", peer=self.client_address)
            self._send_bytes(400, "text/plain; charset=utf-8", b"Invalid Content-Length\n")
            return None
        if lengths and len(lengths[0]) > 10:
            emit("request_rejected", status=413, reason="body_too_large", peer=self.client_address)
            self._send_bytes(
                413,
                "text/plain; charset=utf-8",
                f"Request body exceeds {max_body_bytes} bytes\n".encode("utf-8"),
            )
            return None
        size = int(lengths[0]) if lengths else 0
        if size > max_body_bytes:
            emit("request_rejected", status=413, reason="body_too_large", peer=self.client_address)
            self._send_bytes(
                413,
                "text/plain; charset=utf-8",
                f"Request body exceeds {max_body_bytes} bytes\n".encode("utf-8"),
            )
            return None
        return size

    def handle_expect_100(self) -> bool:
        if self.command not in ALLOWED_METHODS:
            self._send_method_not_allowed()
            return False
        server: SoapHttpServer = self.server  # type: ignore[assignment]
        max_body_bytes = int(server.soap_config["max_body_bytes"])  # type: ignore[arg-type]
        if self._validate_post_length(max_body_bytes) is None:
            return False
        self.send_response_only(100)
        self.end_headers()
        return True

    def _read_body(self, max_body_bytes: int) -> bytes | None:
        size = self._validate_post_length(max_body_bytes)
        if size is None:
            return None
        try:
            body = self.rfile.read(size)
        except (TimeoutError, OSError):
            emit("request_rejected", status=408, reason="body_timeout", peer=self.client_address)
            self._send_bytes(408, "text/plain; charset=utf-8", b"Request body timed out\n")
            return None
        if len(body) != size:
            emit("request_rejected", status=400, reason="incomplete_body", peer=self.client_address)
            self._send_bytes(400, "text/plain; charset=utf-8", b"Incomplete request body\n")
            return None
        return body

    def _endpoint_url(self) -> str:
        server: SoapHttpServer = self.server  # type: ignore[assignment]
        config = server.soap_config
        scheme = "https" if server.tls is not None else "http"
        validated_host = validate_host_header(self.headers.get("Host"))
        if validated_host is not None:
            authority = validated_host
        else:
            host = "127.0.0.1" if config["bind_ip"] == "0.0.0.0" else str(config["bind_ip"])
            port = int(config["tls_port"]) if server.tls is not None else int(config["port"])  # type: ignore[arg-type]
            authority = f"{host}:{port}"
        return f"{scheme}://{authority}{config['service_path']}"

    def do_GET(self) -> None:
        server: SoapHttpServer = self.server  # type: ignore[assignment]
        config = server.soap_config
        service_path = str(config["service_path"])
        try:
            parsed = urlsplit(self.path)
        except ValueError:
            emit("request_rejected", status=400, reason="invalid_target", peer=self.client_address)
            self._send_bytes(400, "text/plain; charset=utf-8", b"Invalid request target\n")
            return
        query_keys = {k.lower() for k in parse_qs(parsed.query, keep_blank_values=True)}
        is_wsdl = (
            (parsed.path == service_path and "wsdl" in query_keys)
            or (parsed.path == "/wsdl")
        )
        if is_wsdl:
            wsdl_bytes = render_wsdl(self._endpoint_url(), str(config["soap_version"]))
            emit(
                "wsdl_served",
                peer=self.client_address,
                tls=server.tls is not None,
                path=self.path[:2048],
                bytes=len(wsdl_bytes),
            )
            self._send_bytes(200, "text/xml; charset=utf-8", wsdl_bytes)
            return
        emit("request_rejected", status=404, reason="not_found", path=self.path[:2048], peer=self.client_address)
        self._send_bytes(
            404,
            "text/plain; charset=utf-8",
            f"Not found. Use GET {service_path}?wsdl or POST {service_path}\n".encode("utf-8"),
        )

    def do_POST(self) -> None:
        server: SoapHttpServer = self.server  # type: ignore[assignment]
        config = server.soap_config
        service_path = str(config["service_path"])
        max_body_bytes = int(config["max_body_bytes"])  # type: ignore[arg-type]
        body = self._read_body(max_body_bytes)
        if body is None:
            return
        try:
            path = urlsplit(self.path).path
        except ValueError:
            emit("request_rejected", status=400, reason="invalid_target", peer=self.client_address)
            self._send_bytes(400, "text/plain; charset=utf-8", b"Invalid request target\n")
            return
        if path != service_path:
            emit("request_rejected", status=404, reason="wrong_service_path", path=self.path[:2048], peer=self.client_address)
            self._send_bytes(
                404,
                "text/plain; charset=utf-8",
                f"SOAP endpoint is {service_path}\n".encode("utf-8"),
            )
            return

        result = handle_soap_post(
            body,
            self.headers.get("Content-Type"),
            self.headers.get("SOAPAction"),
            config,
        )
        emit(
            "soap_request",
            peer=self.client_address,
            tls=server.tls is not None,
            path=path[:2048],
            soap_version=result.soap_version,
            operation=result.operation,
            fault_code=result.fault_code,
            status=result.status,
            response_mode=config["response_mode"],
            **body_fields(body),
        )
        self._send_bytes(result.status, result.content_type, result.body)

    def do_HEAD(self) -> None:
        self._send_method_not_allowed()

    def do_PUT(self) -> None:
        self._send_method_not_allowed()

    def do_DELETE(self) -> None:
        self._send_method_not_allowed()

    def do_PATCH(self) -> None:
        self._send_method_not_allowed()

    def do_OPTIONS(self) -> None:
        self._send_bytes(204, "text/plain; charset=utf-8", b"", extra_headers={"Allow": ALLOW_HEADER})


def run_servers(config: dict[str, object]) -> None:
    slots = threading.BoundedSemaphore(int(config["max_connections"]))  # type: ignore[arg-type]
    bind_ip = str(config["bind_ip"])
    port = int(config["port"])  # type: ignore[arg-type]
    tls_enabled = bool(config["tls_enabled"])
    tls_port = int(config["tls_port"])  # type: ignore[arg-type]

    plain_server = SoapHttpServer((bind_ip, port), config, slots, tls=None)
    servers: list[SoapHttpServer] = [plain_server]
    if tls_enabled:
        try:
            tls_context = make_tls_context()
            https_server = SoapHttpServer((bind_ip, tls_port), config, slots, tls=tls_context)
            servers.append(https_server)
        except BaseException:
            plain_server.server_close()
            raise

    stop_event = threading.Event()
    received_signal: dict[str, int | None] = {"num": None}

    def handle_signal(signum: int, _frame: object) -> None:
        # Keep POSIX signal handler async-safe: never acquire PRINT_LOCK or spawn threads here.
        received_signal["num"] = signum
        stop_event.set()

    signal.signal(signal.SIGTERM, handle_signal)
    signal.signal(signal.SIGINT, handle_signal)

    threads: list[threading.Thread] = []
    for srv in servers:
        thread = threading.Thread(target=srv.serve_forever, kwargs={"poll_interval": 0.25}, daemon=True)
        thread.start()
        threads.append(thread)

    emit(
        "soap_server_ready",
        bind_ip=bind_ip,
        port=port,
        tls_enabled=tls_enabled,
        tls_port=tls_port if tls_enabled else None,
        service_path=config["service_path"],
        soap_version=config["soap_version"],
        response_mode=config["response_mode"],
        max_connections=config["max_connections"],
        max_body_bytes=config["max_body_bytes"],
    )

    try:
        while not stop_event.is_set() and any(thread.is_alive() for thread in threads):
            stop_event.wait(0.25)
        if received_signal["num"] is not None:
            emit("shutdown_requested", signal=received_signal["num"])
    finally:
        for srv in servers:
            srv.shutdown()
            srv.close_connections()
            srv.server_close()
        for thread in threads:
            thread.join(timeout=2)
        emit("soap_server_stopped")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--config-json", required=True, help="Validated SOAP server JSON configuration")
    args = parser.parse_args()
    config = validate_config(json.loads(args.config_json))
    run_servers(config)
    return 0


if __name__ == "__main__":
    sys.exit(main())
