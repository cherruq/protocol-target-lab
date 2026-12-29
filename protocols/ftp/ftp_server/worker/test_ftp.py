"""Unit and live loopback tests for FTP Server worker (pyftpdlib) and client."""
from __future__ import annotations

import atexit
import io
import json
from pathlib import Path
import shutil
import socket
import sys
import tarfile
import tempfile
import threading
import time
import unittest
from unittest.mock import patch

# Load vendored pure-Python wheels and pyftpdlib source archive when running on a host without pip installs.
_THIRD_PARTY = Path(__file__).resolve().parent.parent / "image" / "third-party"
for _wheel in sorted(_THIRD_PARTY.glob("*.whl")):
    if _wheel.name.startswith("setuptools-"):
        continue
    _wheel_str = str(_wheel)
    if _wheel_str not in sys.path:
        sys.path.insert(0, _wheel_str)

_PYFTPDLIB_SDIST = next(_THIRD_PARTY.glob("pyftpdlib-*.tar.gz"), None)
if _PYFTPDLIB_SDIST is not None:
    _EXTRACT_DIR = tempfile.mkdtemp(prefix="plab-ftp-unit-deps-")
    atexit.register(shutil.rmtree, _EXTRACT_DIR, True)
    with tarfile.open(_PYFTPDLIB_SDIST, "r:gz") as _tf:
        _top = _tf.getnames()[0].split("/", 1)[0]
        _members = [m for m in _tf.getmembers() if m.name.startswith(f"{_top}/pyftpdlib/")]
        _tf.extractall(_EXTRACT_DIR, members=_members, filter="data")
    _pkg_parent = str(Path(_EXTRACT_DIR) / _top)
    if _pkg_parent not in sys.path:
        sys.path.insert(0, _pkg_parent)

import client as ftp_client
import server as ftp_server
from ftp_config import redacted_config, validate_config


def free_port_range(span: int = 8) -> tuple[int, int]:
    """Find a free high TCP port range on 127.0.0.1 for passive data tests."""
    for base in range(32000, 58000, span + 2):
        sockets: list[socket.socket] = []
        ok = True
        for port in range(base, base + span):
            sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
            try:
                sock.bind(("127.0.0.1", port))
                sockets.append(sock)
            except OSError:
                sock.close()
                ok = False
                break
        for sock in sockets:
            sock.close()
        if ok:
            return base, base + span - 1
    raise RuntimeError("could not allocate free loopback passive port range")


def base_config(**overrides: object) -> dict[str, object]:
    cfg: dict[str, object] = {
        "bind_ip": "127.0.0.1",
        "port": 2121,
        "passive_port_start": 21100,
        "passive_port_end": 21119,
        "masquerade_address": "",
        "banner": "Protocol Target Lab FTP ready.",
        "anonymous_enabled": True,
        "allow_write": False,
        "username": "labftp",
        "password": "labpass-secret-value",
        "max_file_bytes": 4096,
        "max_connections": 8,
    }
    cfg.update(overrides)
    return cfg


class FtpConfigTests(unittest.TestCase):
    def test_valid_and_redacted_config(self) -> None:
        cfg = validate_config(base_config(masquerade_address="198.51.100.10"))
        self.assertEqual(cfg["port"], 2121)
        self.assertEqual(cfg["masquerade_address"], "198.51.100.10")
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
            ("port", 21105),  # overlaps passive range
            ("passive_port_start", 1023),
            ("passive_port_end", 21099),  # end < start
            ("passive_port_end", 21164),  # span 65 > 64
            ("masquerade_address", "0.0.0.0"),
            ("masquerade_address", "224.0.0.1"),
            ("masquerade_address", "255.255.255.255"),
            ("masquerade_address", "bad-ip"),
            ("banner", ""),
            ("banner", "   "),
            ("banner", "line1\r\nline2"),
            ("banner", "A" * 129),
            ("anonymous_enabled", "yes"),
            ("allow_write", 1),
            ("username", ""),
            ("username", "anonymous"),
            ("username", "ANONYMOUS"),
            ("username", "bad user"),
            ("password", ""),
            ("password", "pass\tword"),
            ("max_file_bytes", 1023),
            ("max_file_bytes", 1048577),
            ("max_connections", 0),
            ("max_connections", 129),
        ]:
            with self.assertRaises(ValueError, msg=f"{key}={value!r}"):
                validate_config(base_config(**{key: value}))

        with self.assertRaises(ValueError):
            validate_config({**base_config(), "unknown_field": 1})


class RunningLoopbackServer:
    """Helper running the real pyftpdlib FTPServer on an ephemeral loopback control port."""

    def __init__(self, config: dict[str, object]) -> None:
        self.config = validate_config(config)
        self.port: int = 0
        self.logs = io.StringIO()
        self._stop = threading.Event()
        self._ready = threading.Event()
        self._error: BaseException | None = None
        self._thread = threading.Thread(target=self._run, daemon=True)

    def _run(self) -> None:
        with tempfile.TemporaryDirectory(prefix="plab-ftp-test-root-") as tmp_root:
            root_path = Path(tmp_root).resolve()
            seeded = ftp_server.seed_fixture_tree(root_path)
            server = None
            try:
                # Bind control socket to port 0 to avoid test port collisions, then patch config port.
                run_cfg = dict(self.config)
                run_cfg["port"] = 0
                server = ftp_server.build_server(run_cfg, str(root_path), seeded)
                self.port = int(server.socket.getsockname()[1])
                self.config["port"] = self.port
                self._ready.set()
                while not self._stop.is_set() and server.ioloop.socket_map:
                    server.ioloop.loop(timeout=0.05, blocking=False)
            except BaseException as exc:
                self._error = exc
                self._ready.set()
            finally:
                if server is not None:
                    try:
                        server.close_all()
                    except Exception:
                        pass

    def __enter__(self) -> "RunningLoopbackServer":
        self._stdout_patch = patch.object(sys, "stdout", self.logs)
        self._stdout_patch.start()
        self._thread.start()
        if not self._ready.wait(timeout=5.0):
            raise TimeoutError("FTP test server failed to start")
        if self._error is not None:
            raise self._error
        return self

    def __exit__(self, *_exc: object) -> None:
        self._stop.set()
        self._thread.join(timeout=5.0)
        self._stdout_patch.stop()


class FtpLoopbackTests(unittest.TestCase):
    def test_readonly_all_suite_and_password_redaction(self) -> None:
        p_start, p_end = free_port_range(8)
        cfg = base_config(
            passive_port_start=p_start,
            passive_port_end=p_end,
            anonymous_enabled=True,
            allow_write=False,
        )
        with RunningLoopbackServer(cfg) as srv:
            health = ftp_client.execute("127.0.0.1", srv.port, "ALL", "ftp", srv.config, health=True)
            self.assertTrue(health["passed"], health)

            report = ftp_client.execute("127.0.0.1", srv.port, "ALL", "ftp", srv.config)
            self.assertTrue(report["passed"], report)
            names = [item["name"] for item in report["checks"]]
            self.assertEqual(names, ["BANNER_LOGIN", "LIST_RETR", "PASV_DATA", "AUTH_REJECT"])

            with self.assertRaises(ValueError):
                ftp_client.execute("127.0.0.1", srv.port, "WRITE_ROUNDTRIP", "ftp", srv.config)

            self.assertNotIn("labpass-secret-value", srv.logs.getvalue())
            self.assertNotIn("labpass-secret-value", json.dumps(report))

    def test_write_roundtrip_oversized_rejection_and_disabled_anonymous(self) -> None:
        p_start, p_end = free_port_range(8)
        cfg = base_config(
            passive_port_start=p_start,
            passive_port_end=p_end,
            masquerade_address="198.51.100.25",
            anonymous_enabled=False,
            allow_write=True,
            max_file_bytes=2048,
        )
        with RunningLoopbackServer(cfg) as srv:
            report_all = ftp_client.execute("127.0.0.1", srv.port, "ALL", "ftp", srv.config)
            self.assertTrue(report_all["passed"], report_all)
            pasv_check = next(c for c in report_all["checks"] if c["name"] == "PASV_DATA")
            self.assertEqual(pasv_check["response"]["advertised_ip"], "198.51.100.25")
            auth_check = next(c for c in report_all["checks"] if c["name"] == "AUTH_REJECT")
            self.assertIn("anonymous_rejected_reply", auth_check["response"])

            report_write = ftp_client.execute("127.0.0.1", srv.port, "WRITE_ROUNDTRIP", "ftp", srv.config)
            self.assertTrue(report_write["passed"], report_write)
            self.assertTrue(report_write["checks"][0]["response"]["partial_cleaned"])
            self.assertTrue(
                str(report_write["checks"][0]["response"]["oversized_rejected_reply"]).startswith("552"),
                report_write,
            )
            self.assertNotIn("labpass-secret-value", srv.logs.getvalue())

    def test_max_connections_limit_rejects_excess_client(self) -> None:
        p_start, p_end = free_port_range(6)
        cfg = base_config(
            passive_port_start=p_start,
            passive_port_end=p_end,
            max_connections=1,
        )
        with RunningLoopbackServer(cfg) as srv:
            first, welcome = ftp_client.connect_ftp("127.0.0.1", srv.port, time.monotonic() + 5.0)
            self.assertTrue(welcome.startswith("220"))
            try:
                with socket.create_connection(("127.0.0.1", srv.port), timeout=2.0) as second:
                    reply = second.recv(512).decode("utf-8", errors="replace")
                    self.assertTrue(reply.startswith("421"), f"expected 421 on excess conn, got {reply!r}")
            finally:
                ftp_client.close_quietly(first)

            # Once first connection closes, next connection succeeds cleanly.
            health = ftp_client.execute("127.0.0.1", srv.port, "ALL", "ftp", srv.config, health=True)
            self.assertTrue(health["passed"], health)

    def test_single_connection_limit_runs_all_and_write_roundtrip(self) -> None:
        p_start, p_end = free_port_range(8)
        cfg = base_config(
            passive_port_start=p_start,
            passive_port_end=p_end,
            anonymous_enabled=True,
            allow_write=True,
            max_file_bytes=2048,
            max_connections=1,
        )
        with RunningLoopbackServer(cfg) as srv:
            report_all = ftp_client.execute("127.0.0.1", srv.port, "ALL", "ftp", srv.config)
            self.assertTrue(report_all["passed"], report_all)

            report_write = ftp_client.execute("127.0.0.1", srv.port, "WRITE_ROUNDTRIP", "ftp", srv.config)
            self.assertTrue(report_write["passed"], report_write)

            # Consecutive single-slot reconnect right after WRITE_ROUNDTRIP must also succeed.
            health = ftp_client.execute("127.0.0.1", srv.port, "ALL", "ftp", srv.config, health=True)
            self.assertTrue(health["passed"], health)

    def test_aborted_appe_preserves_seeded_fixture_and_existing_user_file(self) -> None:
        import ftplib
        from ftp_config import FIXTURE_README_BYTES, FIXTURE_README_PATH

        p_start, p_end = free_port_range(8)
        cfg = base_config(
            passive_port_start=p_start,
            passive_port_end=p_end,
            allow_write=True,
            max_file_bytes=2048,
        )
        with RunningLoopbackServer(cfg) as srv:
            client, _ = ftp_client.connect_ftp("127.0.0.1", srv.port, time.monotonic() + 5.0)
            try:
                client.login("labftp", "labpass-secret-value")
                original_user_bytes = b"pre-existing-user-content\n" * 10
                client.storbinary("STOR user-existing.txt", io.BytesIO(original_user_bytes))

                # Multi-chunk oversized APPE against a pre-existing user file must fail with 552
                # and roll back cleanly to original_user_bytes.
                with self.assertRaises((ftplib.error_perm, OSError)):
                    client.storbinary(
                        "APPE user-existing.txt",
                        io.BytesIO(b"Z" * 3072),
                        blocksize=512,
                    )
            finally:
                ftp_client.close_quietly(client)

            # Reconnect to verify pre-existing user file is completely intact, then test APPE on README.txt.
            verify, _ = ftp_client.connect_ftp("127.0.0.1", srv.port, time.monotonic() + 5.0)
            try:
                verify.login("labftp", "labpass-secret-value")
                user_buf = io.BytesIO()
                verify.retrbinary("RETR user-existing.txt", user_buf.write)
                self.assertEqual(user_buf.getvalue(), original_user_bytes)

                with self.assertRaises((ftplib.error_perm, OSError)):
                    verify.storbinary(
                        f"APPE {FIXTURE_README_PATH}",
                        io.BytesIO(b"R" * 3072),
                        blocksize=512,
                    )
            finally:
                ftp_client.close_quietly(verify)

            check_readme, _ = ftp_client.connect_ftp("127.0.0.1", srv.port, time.monotonic() + 5.0)
            try:
                check_readme.login("labftp", "labpass-secret-value")
                readme_buf = io.BytesIO()
                check_readme.retrbinary(f"RETR {FIXTURE_README_PATH}", readme_buf.write)
                self.assertEqual(readme_buf.getvalue(), FIXTURE_README_BYTES)
            finally:
                ftp_client.close_quietly(check_readme)

    def test_total_byte_quota_and_entry_count_quota_for_stou_and_mkd(self) -> None:
        import ftplib

        p_start, p_end = free_port_range(8)
        cfg = base_config(
            passive_port_start=p_start,
            passive_port_end=p_end,
            allow_write=True,
            max_file_bytes=4096,
        )
        # Tight total quota (10 KiB) so small multi-chunk uploads deterministically hit 552
        # without buffered-write overshoot, and tight entry cap (7 entries: 4 seeded + 3 new).
        with (
            patch.object(ftp_server, "MIN_TOTAL_QUOTA_BYTES", 0),
            patch.object(ftp_server, "MAX_TOTAL_QUOTA_CAP", 10240),
            patch.object(ftp_server, "MAX_ROOT_ENTRIES", 7),
            RunningLoopbackServer(cfg) as srv,
        ):
            client, _ = ftp_client.connect_ftp("127.0.0.1", srv.port, time.monotonic() + 5.0)
            try:
                client.login("labftp", "labpass-secret-value")
                # Two 4000-byte files fit inside 10240 bytes (plus ~361 bytes of fixtures).
                client.storbinary("STOR fill-1.bin", io.BytesIO(b"A" * 4000), blocksize=512)
                client.storbinary("STOR fill-2.bin", io.BytesIO(b"B" * 4000), blocksize=512)

                # A third 3500-byte file stays under max_file_bytes (4096) but exceeds
                # total root quota (10240); must be rejected with 552 and cleaned up.
                reply = ""
                try:
                    client.storbinary("STOR fill-3.bin", io.BytesIO(b"C" * 3500), blocksize=512)
                except ftplib.error_perm as exc:
                    reply = str(exc)
                except OSError:
                    try:
                        reply = client.voidresp()
                    except ftplib.error_perm as perm_exc:
                        reply = str(perm_exc)
                self.assertTrue(reply.startswith("552"), f"expected 552 total quota error, got {reply!r}")
            finally:
                ftp_client.close_quietly(client)

            # Verify partial fill-3.bin was cleaned up and exercise MKD + STOU entry-count quota (550).
            client2, _ = ftp_client.connect_ftp("127.0.0.1", srv.port, time.monotonic() + 5.0)
            try:
                client2.login("labftp", "labpass-secret-value")
                self.assertNotIn("fill-3.bin", client2.nlst())
                # Current entries: README.txt, sample.bin, pub, pub/hello.txt, fill-1.bin, fill-2.bin = 6.
                # Creating 1 directory reaches cap = 7.
                client2.mkd("dir-ok")

                # Next MKD must fail with 550.
                with self.assertRaises(ftplib.error_perm) as mkd_ctx:
                    client2.mkd("dir-over-quota")
                self.assertTrue(str(mkd_ctx.exception).startswith("550"), str(mkd_ctx.exception))

                # Next new-file STOR must fail with 550.
                with self.assertRaises(ftplib.error_perm) as stor_ctx:
                    client2.storbinary("STOR over-quota.txt", io.BytesIO(b"tiny"))
                self.assertTrue(str(stor_ctx.exception).startswith("550"), str(stor_ctx.exception))

                # Next STOU must fail with 450 (pyftpdlib's RFC 959/1123 STOU FilesystemError code).
                with self.assertRaises(ftplib.error_temp) as stou_ctx:
                    client2.storbinary("STOU", io.BytesIO(b"tiny"))
                self.assertTrue(str(stou_ctx.exception).startswith("450"), str(stou_ctx.exception))
            finally:
                ftp_client.close_quietly(client2)


if __name__ == "__main__":
    unittest.main()
