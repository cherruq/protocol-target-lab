"""Unit and live loopback tests for SMTP Server worker (aiosmtpd) and client."""
from __future__ import annotations

import asyncio
import io
import json
from pathlib import Path
import smtplib
import socket
import sys
import threading
import time
import unittest
from unittest.mock import patch

# Load vendored pure-Python wheels when running unit tests on a host without aiosmtpd installed.
_THIRD_PARTY = Path(__file__).resolve().parent.parent / "image" / "third-party"
for _wheel in sorted(_THIRD_PARTY.glob("*.whl")):
    _wheel_str = str(_wheel)
    if _wheel_str not in sys.path:
        sys.path.insert(0, _wheel_str)

import client as smtp_client
import server as smtp_server
from smtp_config import redacted_config, validate_config


def base_config(**overrides: object) -> dict[str, object]:
    cfg: dict[str, object] = {
        "bind_ip": "127.0.0.1",
        "port": 2525,
        "hostname": "mail.protocol-target-lab.test",
        "starttls_enabled": True,
        "auth_mode": "none",
        "username": "labuser",
        "password": "labpass-secret-value",
        "max_message_bytes": 4096,
        "max_connections": 8,
        "response_mode": "accept",
    }
    cfg.update(overrides)
    return cfg


class SmtpConfigTests(unittest.TestCase):
    def test_valid_and_redacted_config(self) -> None:
        cfg = validate_config(base_config())
        self.assertEqual(cfg["port"], 2525)
        safe = redacted_config(cfg)
        self.assertEqual(safe["password"], "[REDACTED]")
        self.assertNotIn("labpass-secret-value", json.dumps(safe))

    def test_rejects_invalid_and_unknown_fields(self) -> None:
        for key, value in [
            ("bind_ip", "224.0.0.1"),
            ("bind_ip", "255.255.255.255"),
            ("bind_ip", "not-an-ip"),
            ("port", 0),
            ("port", 65536),
            ("port", True),
            ("hostname", ""),
            ("hostname", "-bad.example"),
            ("hostname", "bad..example"),
            ("hostname", "bad host"),
            ("starttls_enabled", "true"),
            ("auth_mode", "digest"),
            ("username", ""),
            ("username", "user with space"),
            ("password", "pass\nline"),
            ("max_message_bytes", 1023),
            ("max_message_bytes", 1048577),
            ("max_connections", 0),
            ("max_connections", 129),
            ("response_mode", "drop"),
        ]:
            with self.assertRaises(ValueError, msg=f"{key}={value!r}"):
                validate_config(base_config(**{key: value}))

        with self.assertRaises(ValueError):
            validate_config({**base_config(), "unknown_field": 1})


class RunningLoopbackServer:
    """Helper running the real asyncio aiosmtpd server on an ephemeral loopback port."""

    def __init__(self, config: dict[str, object]) -> None:
        self.config = validate_config(config)
        self.port: int = 0
        self.logs = io.StringIO()
        self._loop: asyncio.AbstractEventLoop | None = None
        self._stop_event: asyncio.Event | None = None
        self._ready = threading.Event()
        self._error: BaseException | None = None
        self._thread = threading.Thread(target=self._run, daemon=True)

    def _run(self) -> None:
        smtp_server.suppress_library_logs()
        self._loop = asyncio.new_event_loop()
        asyncio.set_event_loop(self._loop)

        def on_ready(port: int, stop_event: asyncio.Event) -> None:
            self.port = port
            self._stop_event = stop_event
            self._ready.set()

        # Bind ephemeral port 0 by overriding socket port directly via loop.create_server.
        async def _serve_ephemeral() -> None:
            run_cfg = dict(self.config)
            run_cfg["port"] = 0
            # Patch validate_config already ran; serve() passes config["port"] to create_server.
            await smtp_server.serve(run_cfg, ready_callback=on_ready, install_signals=False)

        try:
            with patch.object(sys, "stdout", self.logs):
                self._loop.run_until_complete(_serve_ephemeral())
        except BaseException as exc:
            self._error = exc
            self._ready.set()
        finally:
            self._loop.close()

    def __enter__(self) -> RunningLoopbackServer:
        self._thread.start()
        if not self._ready.wait(timeout=5.0):
            raise TimeoutError("SMTP loopback test server did not become ready")
        if self._error is not None:
            raise self._error
        return self

    def __exit__(self, *args: object) -> None:
        if self._loop is not None and self._stop_event is not None:
            self._loop.call_soon_threadsafe(self._stop_event.set)
        self._thread.join(timeout=5.0)


class SmtpLoopbackTests(unittest.TestCase):
    def test_starttls_auth_required_mail_flow_and_limits(self) -> None:
        cfg = base_config(
            starttls_enabled=True,
            auth_mode="required",
            response_mode="accept",
            max_message_bytes=2048,
        )
        with RunningLoopbackServer(cfg) as srv:
            deadline = time.monotonic() + 15.0
            ehlo = smtp_client.check_ehlo("127.0.0.1", srv.port, cfg, deadline)
            self.assertTrue(ehlo["passed"], ehlo)

            tls = smtp_client.check_starttls("127.0.0.1", srv.port, cfg, deadline)
            self.assertTrue(tls["passed"], tls)

            auth_checks = smtp_client.check_auth("127.0.0.1", srv.port, cfg, deadline)
            self.assertEqual(len(auth_checks), 4)
            for item in auth_checks:
                self.assertTrue(item["passed"], item)

            flow = smtp_client.check_mail_flow("127.0.0.1", srv.port, cfg, deadline)
            self.assertTrue(flow["passed"], flow)

            limits = smtp_client.check_limits("127.0.0.1", srv.port, cfg, deadline)
            self.assertEqual(len(limits), 2)
            for item in limits:
                self.assertTrue(item["passed"], item)

        # Ensure configured password NEVER leaked into server structured logs.
        log_output = srv.logs.getvalue()
        self.assertNotIn("labpass-secret-value", log_output)
        self.assertIn("smtp_server_ready", log_output)
        self.assertIn("smtp_server_stopped", log_output)

    def test_reject_rcpt_and_tempfail_data_modes_and_auth_none(self) -> None:
        for mode in ("reject_rcpt", "tempfail_data"):
            cfg = base_config(
                starttls_enabled=False,
                auth_mode="none",
                response_mode=mode,
            )
            with RunningLoopbackServer(cfg) as srv:
                deadline = time.monotonic() + 15.0
                ehlo = smtp_client.check_ehlo("127.0.0.1", srv.port, cfg, deadline)
                self.assertTrue(ehlo["passed"], ehlo)
                self.assertNotIn("auth", ehlo["response"]["esmtp_features"])
                self.assertNotIn("starttls", ehlo["response"]["esmtp_features"])

                flow = smtp_client.check_mail_flow("127.0.0.1", srv.port, cfg, deadline)
                self.assertTrue(flow["passed"], flow)

                limits = smtp_client.check_limits("127.0.0.1", srv.port, cfg, deadline)
                for item in limits:
                    self.assertTrue(item["passed"], item)

    def test_connection_limit_enforced_and_allows_starttls_reentry(self) -> None:
        cfg = base_config(starttls_enabled=True, max_connections=1)
        with RunningLoopbackServer(cfg) as srv:
            # First connection must succeed even across STARTTLS re-entry with max_connections=1.
            c1, code1, _ = smtp_client.connect_smtp("127.0.0.1", srv.port, time.monotonic() + 5)
            self.assertEqual(code1, 220)
            try:
                # Second concurrent connection must be rejected with 421.
                with socket.create_connection(("127.0.0.1", srv.port), timeout=2.0) as s2:
                    reply = s2.recv(256)
                    self.assertTrue(reply.startswith(b"421"), reply)

                # First connection can still upgrade via STARTTLS while holding the single slot.
                c1.ehlo("slot1.protocol-target-lab.test")
                c1._host = smtp_client.TLS_SERVER_NAME
                tls_code, _ = c1.starttls(context=smtp_client.make_client_tls_context())
                self.assertEqual(tls_code, 220)
                c1.ehlo("slot1.protocol-target-lab.test")
                self.assertEqual(c1.noop()[0], 250)
            finally:
                smtp_client.close_quietly(c1)

            # Verify slot is promptly reusable after closing c1.
            c_reuse, code_reuse, _ = smtp_client.connect_smtp(
                "127.0.0.1", srv.port, time.monotonic() + 5
            )
            self.assertEqual(code_reuse, 220)
            smtp_client.close_quietly(c_reuse)

    def test_aborted_starttls_handshake_releases_connection_slot_promptly(self) -> None:
        cfg = base_config(starttls_enabled=True, max_connections=1)

        def read_smtp_reply(sock: socket.socket) -> bytes:
            buf = b""
            while True:
                chunk = sock.recv(4096)
                if not chunk:
                    break
                buf += chunk
                lines = buf.split(b"\r\n")
                if (
                    len(lines) >= 2
                    and lines[-1] == b""
                    and len(lines[-2]) >= 4
                    and lines[-2][3:4] == b" "
                ):
                    break
            return buf

        with RunningLoopbackServer(cfg) as srv:
            # Scenario A: send non-TLS garbage after 220 Ready to start TLS and close.
            for payload in (b"NOT-TLS-GARBAGE\r\n", b""):
                with socket.create_connection(("127.0.0.1", srv.port), timeout=2.0) as bad:
                    self.assertTrue(read_smtp_reply(bad).startswith(b"220"))
                    bad.sendall(b"EHLO abort.protocol-target-lab.test\r\n")
                    self.assertTrue(read_smtp_reply(bad).startswith(b"250"))
                    bad.sendall(b"STARTTLS\r\n")
                    self.assertTrue(read_smtp_reply(bad).startswith(b"220"))
                    if payload:
                        bad.sendall(payload)

                # Subsequent normal SMTP connection must succeed promptly without waiting for timeout.
                deadline = time.monotonic() + 2.0
                succeeded = False
                while time.monotonic() < deadline:
                    try:
                        c_ok, code_ok, _ = smtp_client.connect_smtp(
                            "127.0.0.1", srv.port, time.monotonic() + 2.0
                        )
                        try:
                            if code_ok == 220:
                                self.assertEqual(c_ok.noop()[0], 250)
                                succeeded = True
                                break
                        finally:
                            smtp_client.close_quietly(c_ok)
                    except (OSError, smtplib.SMTPException):
                        time.sleep(0.05)
                self.assertTrue(
                    succeeded,
                    f"slot was not released promptly after aborted STARTTLS (payload={payload!r})",
                )


if __name__ == "__main__":
    unittest.main()
