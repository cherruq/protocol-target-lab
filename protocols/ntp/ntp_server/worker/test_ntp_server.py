"""Unit tests for NTP Server configuration, chrony supervision, and ntplib verification."""
from __future__ import annotations

import atexit
import os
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
    _EXTRACT_DIR = tempfile.mkdtemp(prefix="plab-ntp-server-unit-deps-")
    atexit.register(shutil.rmtree, _EXTRACT_DIR, True)
    for _whl in _WHEELS:
        with zipfile.ZipFile(_whl) as _zf:
            _zf.extractall(_EXTRACT_DIR)
    if _EXTRACT_DIR not in sys.path:
        sys.path.insert(0, _EXTRACT_DIR)

import ntplib

from ntp_config import format_ref_id, render_chrony_conf, validate_server_config
from ntp_server_core import build_chronyd_argv, run_daemon
from ntp_verify import check_health, run_verification


def base_config(**overrides: object) -> dict[str, object]:
    cfg: dict[str, object] = {
        "bind_ip": "127.0.0.1",
        "port": 123,
        "stratum": 2,
        "allow_cidr": "0.0.0.0/0",
        "ratelimit_enabled": False,
    }
    cfg.update(overrides)
    return cfg


class _LoopbackNtpResponder:
    """Minimal RFC 5905 UDP responder for unit-testing ntplib verification on host."""

    def __init__(
        self,
        stratum: int = 2,
        leap: int = 0,
        mode: int = 4,
        corrupt_orig: bool = False,
        ref_id: int = 0x7F7F0101,
    ):
        self.stratum = stratum
        self.leap = leap
        self.mode = mode
        self.corrupt_orig = corrupt_orig
        self.ref_id = ref_id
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
            if self.corrupt_orig:
                orig_i ^= 0x1
            reply = struct.pack(
                "!B B B b 11I",
                (self.leap << 6) | (req_ver << 3) | self.mode,
                self.stratum,
                6,
                -20,
                0,
                0,
                self.ref_id,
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


class NtpServerConfigTests(unittest.TestCase):
    def test_valid_config_and_chrony_rendering(self) -> None:
        cfg = validate_server_config(
            base_config(
                bind_ip="0.0.0.0",
                port=11230,
                stratum=4,
                allow_cidr="10.0.0.0/8",
                ratelimit_enabled=True,
            )
        )
        conf = render_chrony_conf(cfg, profile="ntp", pidfile="/tmp/c.pid")
        self.assertIn("port 11230\n", conf)
        self.assertIn("bindaddress 0.0.0.0\n", conf)
        self.assertIn("cmdport 0\n", conf)
        self.assertIn("local stratum 4\n", conf)
        self.assertIn("allow 10.0.0.0/8\n", conf)
        self.assertEqual(conf.count("allow 127.0.0.1/32\n"), 1)
        self.assertIn("ratelimit interval 1 burst 8\n", conf)

        # Non-127.0.0.1 loopback bind_ip must allow both probe_addr and Linux default lo source 127.0.0.1/32
        loopback2_conf = render_chrony_conf(
            base_config(bind_ip="127.0.0.2", allow_cidr="192.168.1.0/24"),
            profile="ntp",
            pidfile="/tmp/c.pid",
        )
        self.assertIn("bindaddress 127.0.0.2\n", loopback2_conf)
        self.assertIn("allow 192.168.1.0/24\n", loopback2_conf)
        self.assertEqual(loopback2_conf.count("allow 127.0.0.2/32\n"), 1)
        self.assertEqual(loopback2_conf.count("allow 127.0.0.1/32\n"), 1)

        # Narrow allow_cidr matching 127.0.0.2/32 still adds 127.0.0.1/32 without duplicating 127.0.0.2/32
        narrow_lo2 = render_chrony_conf(
            base_config(bind_ip="127.0.0.2", allow_cidr="127.0.0.2/32"),
            profile="ntp",
            pidfile="/tmp/c.pid",
        )
        self.assertEqual(narrow_lo2.count("allow 127.0.0.2/32\n"), 1)
        self.assertEqual(narrow_lo2.count("allow 127.0.0.1/32\n"), 1)

        # Default config omits ratelimit and does not duplicate probe allow
        default_conf = render_chrony_conf(base_config(), profile="ntp", pidfile="/tmp/c.pid")
        self.assertNotIn("ratelimit", default_conf)
        self.assertNotIn("allow 127.0.0.1/32", default_conf)

    def test_rejects_invalid_and_injection_inputs(self) -> None:
        for bad in [
            base_config(bind_ip="224.0.0.1"),
            base_config(bind_ip="255.255.255.255"),
            base_config(bind_ip=" 127.0.0.1 "),
            base_config(port=0),
            base_config(port=65536),
            base_config(port=True),
            base_config(stratum=0),
            base_config(stratum=16),
            base_config(allow_cidr="0.0.0.0"),
            base_config(allow_cidr="0.0.0.0/33"),
            base_config(allow_cidr="0.0.0.0/0\nallow all"),
            base_config(ratelimit_enabled="false"),
            base_config(port=None),
            {**base_config(), "reference_id": "LOCL"},
            {**base_config(), "extra": 1},
        ]:
            with self.assertRaises(ValueError, msg=str(bad)):
                validate_server_config(bad)

    def test_format_ref_id_safe_for_stratum_1_and_2(self) -> None:
        self.assertEqual(format_ref_id(0x7F7F0101, 2), "127.127.1.1")
        self.assertEqual(format_ref_id(0x7F7F0101, 1), "127.127.1.1")
        self.assertEqual(format_ref_id(int.from_bytes(b"LOCL", "big"), 1), "LOCL")
        self.assertEqual(format_ref_id(int.from_bytes(b"GPS\x00", "big"), 1), "GPS")

    def test_build_chronyd_argv_never_adjusts_kernel_clock(self) -> None:
        argv = build_chronyd_argv("/usr/local/sbin/chronyd", "/tmp/chrony.conf")
        self.assertEqual(argv, ["/usr/local/sbin/chronyd", "-4", "-d", "-x", "-U", "-f", "/tmp/chrony.conf"])

    def test_daemon_fails_fast_on_unexpected_child_exit(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fake = Path(tmp) / "fake-chronyd"
            fake.write_text("#!/bin/sh\necho 'simulated bind failure'\nexit 7\n", encoding="utf-8")
            os.chmod(fake, 0o755)
            rc = run_daemon("ntp", base_config(port=11230), chronyd_path=str(fake))
            self.assertEqual(rc, 7)

    def test_verification_suite_passes_and_detects_mismatches(self) -> None:
        responder = _LoopbackNtpResponder(stratum=3)
        try:
            cfg = base_config(port=responder.port, stratum=3)
            health = check_health("127.0.0.1", responder.port, "ntp", cfg)
            self.assertTrue(health["passed"], health)

            report = run_verification("127.0.0.1", responder.port, "ntp", "ALL", "ntp-udp", cfg)
            self.assertTrue(report["passed"], report)
            self.assertEqual([c["name"] for c in report["checks"]], ["TIME_QUERY", "VERSION_COMPAT", "PROTOCOL_EDGE"])
            self.assertEqual(sorted(report["checks"][1]["response"].keys()), ["v2", "v3", "v4"])

            wrong_stratum = check_health("127.0.0.1", responder.port, "ntp", base_config(port=responder.port, stratum=2))
            self.assertFalse(wrong_stratum["passed"])
        finally:
            responder.close()

        bad_orig = _LoopbackNtpResponder(stratum=2, corrupt_orig=True)
        try:
            health = check_health("127.0.0.1", bad_orig.port, "ntp", base_config(port=bad_orig.port, stratum=2))
            self.assertFalse(health["passed"])
            self.assertIn("originate timestamp", health["error"])
        finally:
            bad_orig.close()

        bad_refid = _LoopbackNtpResponder(stratum=2, ref_id=0x0A000001)
        try:
            health = check_health("127.0.0.1", bad_refid.port, "ntp", base_config(port=bad_refid.port, stratum=2))
            self.assertFalse(health["passed"])
            self.assertIn("127.127.1.1", health["error"])
        finally:
            bad_refid.close()


if __name__ == "__main__":
    unittest.main()
