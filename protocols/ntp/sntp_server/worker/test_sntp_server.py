"""Unit tests for SNTP Server RFC 4330 profile and verification."""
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
    _EXTRACT_DIR = tempfile.mkdtemp(prefix="plab-sntp-server-unit-deps-")
    atexit.register(shutil.rmtree, _EXTRACT_DIR, True)
    for _whl in _WHEELS:
        with zipfile.ZipFile(_whl) as _zf:
            _zf.extractall(_EXTRACT_DIR)
    if _EXTRACT_DIR not in sys.path:
        sys.path.insert(0, _EXTRACT_DIR)

import ntplib

from ntp_config import render_chrony_conf, validate_server_config
from ntp_verify import check_health, run_verification


class _LoopbackSntpResponder:
    def __init__(self, stratum: int = 2, leap: int = 0):
        self.stratum = stratum
        self.leap = leap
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
            req_ver = (data[0] >> 3) & 0x7
            now_ntp = ntplib.system_to_ntp_time(time.time())
            integ = int(now_ntp)
            frac = int((now_ntp - integ) * (1 << 32))
            orig_i, orig_f = struct.unpack("!2I", data[40:48])
            reply = struct.pack(
                "!B B B b 11I",
                (self.leap << 6) | (req_ver << 3) | 4,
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


class SntpServerTests(unittest.TestCase):
    def test_sntp_profile_renders_stateless_chrony_conf(self) -> None:
        cfg = validate_server_config(
            {
                "bind_ip": "0.0.0.0",
                "port": 123,
                "stratum": 2,
                "allow_cidr": "0.0.0.0/0",
                "ratelimit_enabled": False,
                "reference_id": "LOCL",
            }
        )
        conf = render_chrony_conf(cfg, profile="sntp", pidfile="/tmp/sntp.pid")
        self.assertIn("SNTP profile", conf)
        self.assertIn("cmdport 0\n", conf)
        self.assertIn("local stratum 2\n", conf)
        self.assertNotIn("ratelimit", conf)

    def test_sntp_verification_checks_rfc4330_v3_v4_and_rejects_unsynced(self) -> None:
        responder = _LoopbackSntpResponder(stratum=2)
        try:
            cfg = {
                "bind_ip": "127.0.0.1",
                "port": responder.port,
                "stratum": 2,
                "allow_cidr": "0.0.0.0/0",
                "ratelimit_enabled": False,
                "reference_id": "LOCL",
            }
            self.assertTrue(check_health("127.0.0.1", responder.port, "sntp", cfg)["passed"])
            report = run_verification("127.0.0.1", responder.port, "sntp", "ALL", "sntp-udp", cfg)
            self.assertTrue(report["passed"], report)
            self.assertEqual(sorted(report["checks"][1]["response"].keys()), ["v3", "v4"])
        finally:
            responder.close()

        unsynced = _LoopbackSntpResponder(stratum=2, leap=3)
        try:
            cfg = {
                "bind_ip": "127.0.0.1",
                "port": unsynced.port,
                "stratum": 2,
                "allow_cidr": "0.0.0.0/0",
                "ratelimit_enabled": False,
                "reference_id": "LOCL",
            }
            health = check_health("127.0.0.1", unsynced.port, "sntp", cfg)
            self.assertFalse(health["passed"])
            self.assertIn("unsynchronized", health["error"])
        finally:
            unsynced.close()


if __name__ == "__main__":
    unittest.main()
