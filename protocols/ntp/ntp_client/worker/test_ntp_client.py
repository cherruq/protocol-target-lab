"""Unit tests for NTP Client worker powered by ntplib 0.4.0."""
from __future__ import annotations

import atexit
import io
import json
from pathlib import Path
import shutil
import socket
import struct
import sys
import tempfile
import threading
import time
import unittest
from unittest import mock
import zipfile

_PROTOCOL_ROOT = Path(__file__).resolve().parents[2]
_COMMON_LIB = _PROTOCOL_ROOT / "common" / "lib"
_NTPLIB_DIR = _PROTOCOL_ROOT / "common" / "image" / "third-party" / "ntplib"
if str(_COMMON_LIB) not in sys.path:
    sys.path.insert(0, str(_COMMON_LIB))
_WHEELS = sorted(_NTPLIB_DIR.glob("*.whl"))
if _WHEELS:
    _EXTRACT_DIR = tempfile.mkdtemp(prefix="plab-ntp-client-unit-deps-")
    atexit.register(shutil.rmtree, _EXTRACT_DIR, True)
    for _whl in _WHEELS:
        with zipfile.ZipFile(_whl) as _zf:
            _zf.extractall(_EXTRACT_DIR)
    if _EXTRACT_DIR not in sys.path:
        sys.path.insert(0, _EXTRACT_DIR)

import ntplib

from ntp_client_core import execute_once, run_worker
from ntp_config import validate_client_form


class _MockNtpServer:
    def __init__(self, stratum: int = 2, mode: int = 4):
        self.stratum = stratum
        self.mode = mode
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        self.sock.bind(("127.0.0.1", 0))
        self.sock.settimeout(0.1)
        self.port = self.sock.getsockname()[1]
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._serve, daemon=True)
        self._thread.start()

    def _serve(self) -> None:
        while not self._stop.is_set():
            try:
                data, addr = self.sock.recvfrom(512)
            except socket.timeout:
                continue
            except OSError:
                break
            if len(data) < 48:
                continue
            ver = (data[0] >> 3) & 0x7
            now_ntp = ntplib.system_to_ntp_time(time.time())
            integ = int(now_ntp)
            frac = int((now_ntp - integ) * (1 << 32))
            orig_i, orig_f = struct.unpack("!2I", data[40:48])
            reply = struct.pack(
                "!B B B b 11I",
                (0 << 6) | (ver << 3) | self.mode,
                self.stratum,
                6,
                -20,
                0,
                0,
                0x7F7F0101,
                integ,
                frac,
                orig_i,
                orig_f,
                integ,
                frac,
                integ,
                frac,
            )
            self.sock.sendto(reply, addr)

    def close(self) -> None:
        self._stop.set()
        self.sock.close()
        self._thread.join(timeout=1.0)


class NtpClientWorkerTests(unittest.TestCase):
    def test_validates_ntp_versions_and_rejects_bad_inputs(self) -> None:
        for ver in (2, 3, 4):
            cfg = validate_client_form(
                {
                    "host": "127.0.0.1",
                    "port": 123,
                    "version": ver,
                    "timeout_ms": 2000,
                    "count": 1,
                    "interval_ms": 0,
                },
                (2, 3, 4),
            )
            self.assertEqual(cfg["version"], ver)

        for overrides in [
            {"host": "0.0.0.0"},
            {"host": "255.255.255.255"},
            {"port": 0},
            {"version": 1},
            {"version": 5},
            {"timeout_ms": 100},
            {"timeout_ms": 15001},
            {"count": 0},
            {"count": 101},
            {"interval_ms": -1},
            {"interval_ms": 5001},
            {"extra": 1},
        ]:
            raw = {
                "host": "127.0.0.1",
                "port": 123,
                "version": 4,
                "timeout_ms": 2000,
                "count": 1,
                "interval_ms": 0,
                **overrides,
            }
            with self.assertRaises(ValueError, msg=str(overrides)):
                validate_client_form(raw, (2, 3, 4))

    def test_execute_once_and_worker_loop(self) -> None:
        srv = _MockNtpServer(stratum=2)
        try:
            form = {
                "host": "127.0.0.1",
                "port": srv.port,
                "version": 4,
                "timeout_ms": 1500,
                "count": 2,
                "interval_ms": 0,
            }
            res = execute_once(form, profile="ntp")
            self.assertTrue(res["responded"], res)
            self.assertEqual(res["version"], 4)
            self.assertEqual(res["mode"], 4)
            self.assertEqual(res["stratum"], 2)
            self.assertEqual(res["ref_id"], "127.127.1.1")
            self.assertIsNone(res["error"])

            stdin = io.StringIO(json.dumps(form) + "\nsend\nsend\nquit\n")
            stdout = io.StringIO()
            with mock.patch.object(sys, "stdin", stdin), mock.patch.object(sys, "stdout", stdout):
                rc = run_worker("ntp", (2, 3, 4))
            self.assertEqual(rc, 0)
            lines = stdout.getvalue().splitlines()
            self.assertEqual(lines[0], "ready")
            self.assertEqual(len(lines), 3)
            for payload in lines[1:]:
                parsed = json.loads(payload)
                self.assertTrue(parsed["responded"])
                self.assertEqual(parsed["stratum"], 2)
        finally:
            srv.close()

    def test_timeout_reports_clean_error(self) -> None:
        # Bind an unanswering UDP port so recvfrom times out cleanly.
        silent = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        silent.bind(("127.0.0.1", 0))
        port = silent.getsockname()[1]
        try:
            res = execute_once(
                {
                    "host": "127.0.0.1",
                    "port": port,
                    "version": 4,
                    "timeout_ms": 250,
                    "count": 1,
                    "interval_ms": 0,
                },
                profile="ntp",
            )
            self.assertFalse(res["responded"])
            self.assertEqual(res["error"]["kind"], "timeout")
        finally:
            silent.close()


if __name__ == "__main__":
    unittest.main()
