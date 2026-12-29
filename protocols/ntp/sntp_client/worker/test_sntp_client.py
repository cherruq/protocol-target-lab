"""Unit tests for SNTP Client worker (RFC 4330 SNTP v3/v4)."""
from __future__ import annotations

import atexit
from pathlib import Path
import shutil
import socket
import struct
import sys
import tempfile
import threading
import time
import unittest
import zipfile

_PROTOCOL_ROOT = Path(__file__).resolve().parents[2]
_COMMON_LIB = _PROTOCOL_ROOT / "common" / "lib"
_NTPLIB_DIR = _PROTOCOL_ROOT / "common" / "image" / "third-party" / "ntplib"
if str(_COMMON_LIB) not in sys.path:
    sys.path.insert(0, str(_COMMON_LIB))
_WHEELS = sorted(_NTPLIB_DIR.glob("*.whl"))
if _WHEELS:
    _EXTRACT_DIR = tempfile.mkdtemp(prefix="plab-sntp-client-unit-deps-")
    atexit.register(shutil.rmtree, _EXTRACT_DIR, True)
    for _whl in _WHEELS:
        with zipfile.ZipFile(_whl) as _zf:
            _zf.extractall(_EXTRACT_DIR)
    if _EXTRACT_DIR not in sys.path:
        sys.path.insert(0, _EXTRACT_DIR)

import ntplib

from ntp_client_core import execute_once
from ntp_config import validate_client_form


class _MockSntpServer:
    def __init__(self, stratum: int = 2, mode: int = 4, bad_orig: bool = False):
        self.stratum = stratum
        self.mode = mode
        self.bad_orig = bad_orig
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
            if self.bad_orig:
                orig_f ^= 0xFF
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


class SntpClientWorkerTests(unittest.TestCase):
    def test_sntp_allows_only_v3_and_v4(self) -> None:
        for ver in (3, 4):
            cfg = validate_client_form(
                {
                    "host": "127.0.0.1",
                    "port": 123,
                    "version": ver,
                    "timeout_ms": 2000,
                    "count": 1,
                    "interval_ms": 0,
                },
                (3, 4),
            )
            self.assertEqual(cfg["version"], ver)

        with self.assertRaises(ValueError):
            validate_client_form(
                {
                    "host": "127.0.0.1",
                    "port": 123,
                    "version": 2,
                    "timeout_ms": 2000,
                    "count": 1,
                    "interval_ms": 0,
                },
                (3, 4),
            )

    def test_sntp_enforces_rfc4330_reply_fields(self) -> None:
        ok_srv = _MockSntpServer(stratum=2, mode=4)
        try:
            res = execute_once(
                {
                    "host": "127.0.0.1",
                    "port": ok_srv.port,
                    "version": 4,
                    "timeout_ms": 1500,
                    "count": 1,
                    "interval_ms": 0,
                },
                profile="sntp",
            )
            self.assertTrue(res["responded"], res)
            self.assertEqual(res["mode"], 4)
            self.assertEqual(res["stratum"], 2)
        finally:
            ok_srv.close()

        # Rejects mode != 4 (e.g. symmetric passive mode 2)
        bad_mode = _MockSntpServer(stratum=2, mode=2)
        try:
            res = execute_once(
                {
                    "host": "127.0.0.1",
                    "port": bad_mode.port,
                    "version": 4,
                    "timeout_ms": 1500,
                    "count": 1,
                    "interval_ms": 0,
                },
                profile="sntp",
            )
            self.assertFalse(res["responded"])
            self.assertEqual(res["error"]["kind"], "protocol")
        finally:
            bad_mode.close()

        # Rejects Kiss-o'-Death stratum 0
        kod = _MockSntpServer(stratum=0, mode=4)
        try:
            res = execute_once(
                {
                    "host": "127.0.0.1",
                    "port": kod.port,
                    "version": 4,
                    "timeout_ms": 1500,
                    "count": 1,
                    "interval_ms": 0,
                },
                profile="sntp",
            )
            self.assertFalse(res["responded"])
            self.assertEqual(res["error"]["kind"], "protocol")
        finally:
            kod.close()

        # Rejects mismatched Originate Timestamp
        bad_orig = _MockSntpServer(stratum=2, mode=4, bad_orig=True)
        try:
            res = execute_once(
                {
                    "host": "127.0.0.1",
                    "port": bad_orig.port,
                    "version": 3,
                    "timeout_ms": 1500,
                    "count": 1,
                    "interval_ms": 0,
                },
                profile="sntp",
            )
            self.assertFalse(res["responded"])
            self.assertEqual(res["error"]["kind"], "protocol")
        finally:
            bad_orig.close()


if __name__ == "__main__":
    unittest.main()
