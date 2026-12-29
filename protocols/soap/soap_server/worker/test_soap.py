"""Unit and live-loopback tests for SOAP 1.1/1.2 + WSDL 1.1 worker."""
from __future__ import annotations

import http.client
import json
import socket
import subprocess
import sys
import threading
import unittest
from pathlib import Path
from xml.etree import ElementTree as ET

from soap_protocol import (
    LAB_NS,
    SOAP11_CONTENT_TYPE,
    SOAP11_NS,
    SOAP12_CONTENT_TYPE,
    SOAP12_NS,
    WSDL_NS,
    WSDL_SOAP_NS,
    handle_soap_post,
    parse_xml_safe,
    render_wsdl,
    validate_config,
    validate_host_header,
)
from server import SoapHttpServer, make_tls_context


def base_config(**overrides: object) -> dict[str, object]:
    cfg: dict[str, object] = {
        "bind_ip": "127.0.0.1",
        "port": 8080,
        "tls_enabled": False,
        "tls_port": 8443,
        "service_path": "/soap",
        "soap_version": "both",
        "response_mode": "normal",
        "max_connections": 32,
        "max_body_bytes": 65536,
    }
    cfg.update(overrides)
    return validate_config(cfg)


def wrap_soap(version: str, inner: str) -> bytes:
    ns = SOAP12_NS if version == "1.2" else SOAP11_NS
    return (
        '<?xml version="1.0" encoding="utf-8"?>'
        f'<env:Envelope xmlns:env="{ns}"><env:Body>{inner}</env:Body></env:Envelope>'
    ).encode("utf-8")


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


class SoapProtocolUnitTests(unittest.TestCase):
    def test_config_validation_strict(self) -> None:
        cfg = base_config()
        self.assertEqual(cfg["port"], 8080)
        self.assertEqual(cfg["service_path"], "/soap")

        invalid_cases = [
            {"bind_ip": "224.0.0.1"},
            {"bind_ip": "255.255.255.255"},
            {"port": 0},
            {"port": 70000},
            {"tls_enabled": True, "port": 8080, "tls_port": 8080},
            {"service_path": "soap"},
            {"service_path": "/soap?wsdl"},
            {"service_path": "/../etc"},
            {"service_path": "//soap"},
            {"soap_version": "2.0"},
            {"response_mode": "drop"},
            {"max_connections": 0},
            {"max_connections": 129},
            {"max_body_bytes": 512},
            {"max_body_bytes": 2 * 1024 * 1024},
            {"extra_field": 1},
        ]
        for patch in invalid_cases:
            raw = dict(base_config())
            raw.update(patch)
            with self.assertRaises(ValueError, msg=f"expected failure for {patch}"):
                validate_config(raw)

    def test_wsdl_document_is_valid_and_deterministic(self) -> None:
        wsdl = render_wsdl("http://127.0.0.1:8080/soap", "both")
        root = parse_xml_safe(wsdl, 65536)
        self.assertEqual(root.tag, f"{{{WSDL_NS}}}definitions")
        ops = {
            el.attrib["name"]
            for el in root.findall(f".//{{{WSDL_NS}}}portType/{{{WSDL_NS}}}operation")
        }
        self.assertEqual(ops, {"Ping", "Echo", "Add"})
        addr = root.find(f".//{{{WSDL_SOAP_NS}}}address")
        self.assertIsNotNone(addr)
        assert addr is not None
        self.assertEqual(addr.attrib["location"], "http://127.0.0.1:8080/soap")

    def test_soap11_and_soap12_operations(self) -> None:
        cfg = base_config()
        for version, ct in (("1.1", SOAP11_CONTENT_TYPE), ("1.2", SOAP12_CONTENT_TYPE)):
            # Ping
            res = handle_soap_post(
                wrap_soap(version, f'<lab:Ping xmlns:lab="{LAB_NS}"><lab:nonce>abc123</lab:nonce></lab:Ping>'),
                ct,
                f'"{LAB_NS}#Ping"' if version == "1.1" else None,
                cfg,
            )
            self.assertEqual(res.status, 200)
            self.assertEqual(res.soap_version, version)
            self.assertEqual(res.operation, "Ping")
            root = ET.fromstring(res.body)
            self.assertIn("pong", res.body.decode("utf-8"))
            self.assertIn("abc123", res.body.decode("utf-8"))
            self.assertTrue(root.tag.endswith("Envelope"))

            # Echo
            res = handle_soap_post(
                wrap_soap(version, f'<lab:Echo xmlns:lab="{LAB_NS}"><lab:message>hello &amp; world</lab:message></lab:Echo>'),
                ct,
                None,
                cfg,
            )
            self.assertEqual(res.status, 200)
            self.assertIn("hello &amp; world", res.body.decode("utf-8"))
            self.assertIn("<lab:length>13</lab:length>", res.body.decode("utf-8"))

            # Add
            res = handle_soap_post(
                wrap_soap(version, f'<lab:Add xmlns:lab="{LAB_NS}"><lab:a>-10</lab:a><lab:b>52</lab:b></lab:Add>'),
                ct,
                None,
                cfg,
            )
            self.assertEqual(res.status, 200)
            self.assertIn("<lab:sum>42</lab:sum>", res.body.decode("utf-8"))

    def test_soap_version_enforcement(self) -> None:
        cfg11 = base_config(soap_version="1.1")
        res = handle_soap_post(
            wrap_soap("1.2", f'<lab:Ping xmlns:lab="{LAB_NS}"/>'),
            SOAP12_CONTENT_TYPE,
            None,
            cfg11,
        )
        self.assertEqual(res.status, 500)
        self.assertEqual(res.soap_version, "1.1")
        self.assertEqual(res.fault_code, "soap:VersionMismatch")

        cfg12 = base_config(soap_version="1.2")
        res = handle_soap_post(
            wrap_soap("1.1", f'<lab:Ping xmlns:lab="{LAB_NS}"/>'),
            SOAP11_CONTENT_TYPE,
            None,
            cfg12,
        )
        self.assertEqual(res.status, 500)
        self.assertEqual(res.soap_version, "1.2")
        self.assertEqual(res.fault_code, "env:VersionMismatch")

    def test_xxe_doctype_and_malformed_xml_rejected(self) -> None:
        cfg = base_config()
        xxe = (
            b'<?xml version="1.0" encoding="utf-8"?>'
            b'<!DOCTYPE foo [<!ENTITY xxe SYSTEM "file:///etc/passwd">]>'
            b'<soap:Envelope xmlns:soap="http://schemas.xmlsoap.org/soap/envelope/">'
            b'<soap:Body><lab:Echo xmlns:lab="http://protocol-target-lab.test/soap/v1">'
            b"<lab:message>&xxe;</lab:message></lab:Echo></soap:Body></soap:Envelope>"
        )
        res = handle_soap_post(xxe, SOAP11_CONTENT_TYPE, None, cfg)
        self.assertEqual(res.status, 500)
        self.assertEqual(res.fault_code, "soap:Client")
        self.assertIn("DOCTYPE", res.body.decode("utf-8"))

        bad = handle_soap_post(b"<soap:Envelope><unclosed", SOAP12_CONTENT_TYPE, None, cfg)
        self.assertEqual(bad.status, 400)
        self.assertEqual(bad.fault_code, "env:Sender")

        unknown = handle_soap_post(
            wrap_soap("1.2", f'<lab:UnknownOp xmlns:lab="{LAB_NS}"/>'),
            SOAP12_CONTENT_TYPE,
            None,
            cfg,
        )
        self.assertEqual(unknown.status, 400)
        self.assertEqual(unknown.fault_code, "env:Sender")

        bad_add = handle_soap_post(
            wrap_soap("1.1", f'<lab:Add xmlns:lab="{LAB_NS}"><lab:a>abc</lab:a><lab:b>2</lab:b></lab:Add>'),
            SOAP11_CONTENT_TYPE,
            None,
            cfg,
        )
        self.assertEqual(bad_add.status, 500)
        self.assertEqual(bad_add.fault_code, "soap:Client")

    def test_response_modes(self) -> None:
        req = wrap_soap("1.1", f'<lab:Ping xmlns:lab="{LAB_NS}"/>')
        fault_res = handle_soap_post(req, SOAP11_CONTENT_TYPE, None, base_config(response_mode="soap_fault"))
        self.assertEqual(fault_res.status, 500)
        self.assertEqual(fault_res.fault_code, "soap:Server")

        http_res = handle_soap_post(req, SOAP11_CONTENT_TYPE, None, base_config(response_mode="http_error"))
        self.assertEqual(http_res.status, 503)

        malformed_res = handle_soap_post(req, SOAP11_CONTENT_TYPE, None, base_config(response_mode="malformed_xml"))
        self.assertEqual(malformed_res.status, 200)
        with self.assertRaises(ValueError):
            parse_xml_safe(malformed_res.body, 65536)

    def test_live_server_and_client_http_and_tls_roundtrip(self) -> None:
        http_port = free_port()
        tls_port = free_port()
        while tls_port == http_port:
            tls_port = free_port()
        cfg = base_config(
            port=http_port,
            tls_enabled=True,
            tls_port=tls_port,
            service_path="/services/soap",
        )
        slots = threading.BoundedSemaphore(16)
        http_srv = SoapHttpServer(("127.0.0.1", http_port), cfg, slots, tls=None)
        https_srv = SoapHttpServer(("127.0.0.1", tls_port), cfg, slots, tls=make_tls_context())
        t1 = threading.Thread(target=http_srv.serve_forever, kwargs={"poll_interval": 0.1}, daemon=True)
        t2 = threading.Thread(target=https_srv.serve_forever, kwargs={"poll_interval": 0.1}, daemon=True)
        t1.start()
        t2.start()
        try:
            client_script = Path(__file__).resolve().parent / "client.py"
            for extra in (["--method", "ALL"], ["--health"]):
                proc = subprocess.run(
                    [
                        sys.executable,
                        "-B",
                        str(client_script),
                        "--host",
                        "127.0.0.1",
                        "--port",
                        str(http_port),
                        "--path",
                        "/services/soap",
                        "--config-json",
                        json.dumps(cfg),
                        *extra,
                    ],
                    capture_output=True,
                    text=True,
                    timeout=15,
                    check=False,
                )
                self.assertEqual(proc.returncode, 0, f"stderr={proc.stderr} stdout={proc.stdout}")
                report = json.loads(proc.stdout)
                self.assertTrue(report["passed"], report)
        finally:
            http_srv.shutdown()
            https_srv.shutdown()
            http_srv.close_connections()
            https_srv.close_connections()
            http_srv.server_close()
            https_srv.server_close()
            t1.join(timeout=2)
            t2.join(timeout=2)

    def test_host_header_validation_and_control_char_sanitization(self) -> None:
        for valid in (
            "127.0.0.1:8080",
            "127.0.0.1",
            "protocol-target-lab.test:8443",
            "example.com",
            "[::1]:8080",
            "[2001:db8::1]",
        ):
            self.assertEqual(validate_host_header(valid), valid)

        for invalid in (
            "",
            "   ",
            "evil.test:0",
            "evil.test:70000",
            "evil.test/inject",
            "evil.test?a=1",
            "evil.test#frag",
            'evil.test"><x/>',
            "evil.test\x07:8080",
            "user@evil.test",
            "evil host",
            "999.999.999.999:8080",
        ):
            self.assertIsNone(validate_host_header(invalid), msg=f"should reject {invalid!r}")

        # Control characters in Content-Type must be stripped so SOAP Fault stays valid XML 1.0.
        cfg = base_config()
        res = handle_soap_post(
            wrap_soap("1.1", f'<lab:Ping xmlns:lab="{LAB_NS}"/>'),
            "application/octet\x00\x07\x1b-stream",
            None,
            cfg,
        )
        self.assertEqual(res.status, 500)
        parsed = parse_xml_safe(res.body, 65536)
        self.assertTrue(parsed.tag.endswith("Envelope"))

        # Live WSDL request with malicious Host headers must fall back to configured authority.
        port = free_port()
        live_cfg = base_config(port=port)
        srv = SoapHttpServer(("127.0.0.1", port), live_cfg, threading.BoundedSemaphore(8))
        thread = threading.Thread(target=srv.serve_forever, kwargs={"poll_interval": 0.1}, daemon=True)
        thread.start()
        try:
            for bad_host in ('evil.test"><injected/>', "evil.test/path?q=1", "evil.test\x07:8080"):
                with socket.create_connection(("127.0.0.1", port), timeout=3) as sock:
                    req = f"GET /soap?wsdl HTTP/1.1\r\nHost: {bad_host}\r\nConnection: close\r\n\r\n".encode("latin1")
                    sock.sendall(req)
                    raw = b""
                    while chunk := sock.recv(4096):
                        raw += chunk
                _, _, body = raw.partition(b"\r\n\r\n")
                root = parse_xml_safe(body, 65536)
                addr = root.find(f".//{{{WSDL_SOAP_NS}}}address")
                assert addr is not None
                self.assertEqual(addr.attrib["location"], f"http://127.0.0.1:{port}/soap")
        finally:
            srv.shutdown()
            srv.close_connections()
            srv.server_close()
            thread.join(timeout=2)

    def test_expect_100_methods_and_max_connections_one_sequential_race(self) -> None:
        port = free_port()
        cfg = base_config(port=port, max_connections=1, max_body_bytes=1024)
        srv = SoapHttpServer(("127.0.0.1", port), cfg, threading.BoundedSemaphore(1))
        thread = threading.Thread(target=srv.serve_forever, kwargs={"poll_interval": 0.1}, daemon=True)
        thread.start()
        try:
            # 1. Rapid sequential GET ?wsdl + POST /soap with max_connections=1 must never race into 503.
            ping_body = wrap_soap("1.1", f'<lab:Ping xmlns:lab="{LAB_NS}"/>')
            for _ in range(5):
                conn = http.client.HTTPConnection("127.0.0.1", port, timeout=3)
                conn.request("GET", "/soap?wsdl", headers={"Connection": "close"})
                resp = conn.getresponse()
                body = resp.read()
                conn.close()
                self.assertEqual(resp.status, 200)
                self.assertIn(b"LabSoapService", body)

                conn = http.client.HTTPConnection("127.0.0.1", port, timeout=3)
                conn.request(
                    "POST",
                    "/soap",
                    body=ping_body,
                    headers={"Content-Type": SOAP11_CONTENT_TYPE, "Connection": "close"},
                )
                resp = conn.getresponse()
                body = resp.read()
                conn.close()
                self.assertEqual(resp.status, 200)
                self.assertIn(b"pong", body)

            # 2. Unsupported and unknown HTTP methods consistently return 405 with Allow: GET, POST, OPTIONS.
            for method in ("HEAD", "PUT", "DELETE", "PATCH", "TRACE"):
                conn = http.client.HTTPConnection("127.0.0.1", port, timeout=3)
                conn.request(method, "/soap", headers={"Connection": "close"})
                resp = conn.getresponse()
                resp.read()
                conn.close()
                self.assertEqual(resp.status, 405, msg=f"method={method}")
                self.assertEqual(resp.getheader("Allow"), "GET, POST, OPTIONS", msg=f"method={method}")

            # 3. Expect: 100-continue rejects oversized Content-Length and chunked Transfer-Encoding early.
            for raw_req, expected_status in (
                (
                    b"POST /soap HTTP/1.1\r\nHost: 127.0.0.1\r\nExpect: 100-continue\r\nContent-Length: 2048\r\n\r\n",
                    b"HTTP/1.1 413 ",
                ),
                (
                    b"POST /soap HTTP/1.1\r\nHost: 127.0.0.1\r\nExpect: 100-continue\r\nTransfer-Encoding: chunked\r\n\r\n",
                    b"HTTP/1.1 501 ",
                ),
            ):
                with socket.create_connection(("127.0.0.1", port), timeout=3) as sock:
                    sock.sendall(raw_req)
                    reply = sock.recv(4096)
                self.assertTrue(reply.startswith(expected_status), msg=f"got {reply!r}")
                self.assertNotIn(b"100 Continue", reply)

            # 4. True concurrent saturation when max_connections=1 still rejects with 503.
            with socket.create_connection(("127.0.0.1", port), timeout=3) as held:
                held.sendall(b"POST /soap HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 100\r\n\r\n")
                with socket.create_connection(("127.0.0.1", port), timeout=3) as second:
                    second.sendall(b"GET /soap?wsdl HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
                    reply = second.recv(4096)
                self.assertTrue(reply.startswith(b"HTTP/1.1 503 "), msg=f"got {reply!r}")
        finally:
            srv.shutdown()
            srv.close_connections()
            srv.server_close()
            thread.join(timeout=2)


if __name__ == "__main__":
    unittest.main()
