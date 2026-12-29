"""Loopback tests for Modbus ASCII Server."""
from __future__ import annotations

import asyncio
import atexit
from pathlib import Path
import shutil
import sys
import tempfile
import time
import unittest
import zipfile

_PROTOCOL_ROOT = Path(__file__).resolve().parents[2]
_COMMON_LIB = _PROTOCOL_ROOT / "common" / "lib"
_THIRD_PARTY = _PROTOCOL_ROOT / "common" / "image" / "third-party"
if str(_COMMON_LIB) not in sys.path:
    sys.path.insert(0, str(_COMMON_LIB))
_WHEELS = sorted(_THIRD_PARTY.glob("*.whl"))
if _WHEELS:
    _EXTRACT_DIR = tempfile.mkdtemp(prefix="plab-modbus-ascii-unit-deps-")
    atexit.register(shutil.rmtree, _EXTRACT_DIR, True)
    for _whl in _WHEELS:
        with zipfile.ZipFile(_whl) as _zf:
            _zf.extractall(_EXTRACT_DIR)
    if _EXTRACT_DIR not in sys.path:
        sys.path.insert(0, _EXTRACT_DIR)

from modbus_config import validate_server_config
from modbus_server_core import serve_async
from modbus_verify import run_verification


class ModbusAsciiLoopbackTests(unittest.TestCase):
    def test_ascii_all_and_write_roundtrip(self) -> None:
        cfg = validate_server_config(
            {
                "bind_ip": "127.0.0.1",
                "port": 5021,
                "unit_id": 5,
                "allow_write": True,
                "holding_register_seed": [7, 14, 21, 28],
                "max_connections": 2,
                "response_mode": "normal",
            }
        )

        async def _inner():
            stop = asyncio.Event()
            ready_port: asyncio.Future[int] = asyncio.get_running_loop().create_future()

            def on_ready(port: int) -> None:
                if not ready_port.done():
                    ready_port.set_result(port)

            task = asyncio.create_task(
                serve_async(
                    cfg,
                    framer_name="ascii",
                    transport_label="Modbus ASCII (TCP/PTY serial stream)",
                    bind_port=0,
                    ready_callback=on_ready,
                    stop_event=stop,
                    install_signals=False,
                )
            )
            try:
                port = await asyncio.wait_for(ready_port, timeout=5.0)
                health = await run_verification(
                    host="127.0.0.1",
                    port=port,
                    framer_name="ascii",
                    method="ALL",
                    config=cfg,
                    health=True,
                    deadline=time.monotonic() + 15.0,
                )
                checks = await run_verification(
                    host="127.0.0.1",
                    port=port,
                    framer_name="ascii",
                    method="ALL",
                    config=cfg,
                    health=False,
                    deadline=time.monotonic() + 15.0,
                )
                wr = await run_verification(
                    host="127.0.0.1",
                    port=port,
                    framer_name="ascii",
                    method="WRITE_ROUNDTRIP",
                    config=cfg,
                    health=False,
                    deadline=time.monotonic() + 15.0,
                )
                return health, checks, wr
            finally:
                stop.set()
                await asyncio.wait_for(task, timeout=5.0)

        health, checks, wr = asyncio.run(_inner())
        self.assertTrue(all(c["passed"] for c in health), health)
        self.assertTrue(all(c["passed"] for c in checks), checks)
        self.assertTrue(all(c["passed"] for c in wr), wr)


if __name__ == "__main__":
    unittest.main()
