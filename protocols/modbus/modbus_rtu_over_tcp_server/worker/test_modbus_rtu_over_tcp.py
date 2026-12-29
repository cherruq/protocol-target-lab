"""Loopback tests for Modbus RTU over TCP Server."""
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
    _EXTRACT_DIR = tempfile.mkdtemp(prefix="plab-modbus-rtu-tcp-unit-deps-")
    atexit.register(shutil.rmtree, _EXTRACT_DIR, True)
    for _whl in _WHEELS:
        with zipfile.ZipFile(_whl) as _zf:
            _zf.extractall(_EXTRACT_DIR)
    if _EXTRACT_DIR not in sys.path:
        sys.path.insert(0, _EXTRACT_DIR)

from modbus_config import validate_server_config
from modbus_server_core import serve_async
from modbus_verify import run_verification


class ModbusRtuOverTcpLoopbackTests(unittest.TestCase):
    def _run_suite(self, config: dict[str, object], method: str, health: bool = False):
        async def _inner():
            stop = asyncio.Event()
            ready_port: asyncio.Future[int] = asyncio.get_running_loop().create_future()

            def on_ready(port: int) -> None:
                if not ready_port.done():
                    ready_port.set_result(port)

            server_task = asyncio.create_task(
                serve_async(
                    config,
                    framer_name="rtu",
                    transport_label="Modbus RTU over TCP",
                    bind_port=0,
                    ready_callback=on_ready,
                    stop_event=stop,
                    install_signals=False,
                )
            )
            try:
                port = await asyncio.wait_for(ready_port, timeout=5.0)
                return await run_verification(
                    host="127.0.0.1",
                    port=port,
                    framer_name="rtu",
                    method=method,
                    config=config,
                    health=health,
                    deadline=time.monotonic() + 15.0,
                )
            finally:
                stop.set()
                await asyncio.wait_for(server_task, timeout=5.0)

        return asyncio.run(_inner())

    def test_rtu_over_tcp_all_and_write_roundtrip(self) -> None:
        cfg = validate_server_config(
            {
                "bind_ip": "127.0.0.1",
                "port": 502,
                "unit_id": 3,
                "allow_write": True,
                "holding_register_seed": [42, 84, 126],
                "max_connections": 4,
                "response_mode": "normal",
            }
        )
        health = self._run_suite(cfg, "ALL", health=True)
        self.assertTrue(all(c["passed"] for c in health), health)
        checks = self._run_suite(cfg, "ALL")
        self.assertTrue(all(c["passed"] for c in checks), checks)
        wr = self._run_suite(cfg, "WRITE_ROUNDTRIP")
        self.assertTrue(all(c["passed"] for c in wr), wr)


if __name__ == "__main__":
    unittest.main()
