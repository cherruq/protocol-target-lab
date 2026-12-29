"""Unit and loopback tests for Modbus TCP Server and shared pymodbus core."""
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
    _EXTRACT_DIR = tempfile.mkdtemp(prefix="plab-modbus-tcp-unit-deps-")
    atexit.register(shutil.rmtree, _EXTRACT_DIR, True)
    for _whl in _WHEELS:
        with zipfile.ZipFile(_whl) as _zf:
            _zf.extractall(_EXTRACT_DIR)
    if _EXTRACT_DIR not in sys.path:
        sys.path.insert(0, _EXTRACT_DIR)

from pymodbus import FramerType
from pymodbus.client import AsyncModbusTcpClient

from modbus_config import DEFAULT_COILS, validate_server_config
from modbus_server_core import serve_async
from modbus_verify import run_verification


def base_config(**overrides: object) -> dict[str, object]:
    cfg: dict[str, object] = {
        "bind_ip": "127.0.0.1",
        "port": 502,
        "unit_id": 1,
        "allow_write": False,
        "holding_register_seed": [100, 200, 300, 400],
        "max_connections": 32,
        "response_mode": "normal",
    }
    cfg.update(overrides)
    return cfg


class ModbusConfigTests(unittest.TestCase):
    def test_valid_config(self) -> None:
        cfg = validate_server_config(base_config(unit_id=247, holding_register_seed=[0, 65535]))
        self.assertEqual(cfg["port"], 502)
        self.assertEqual(cfg["unit_id"], 247)
        self.assertEqual(cfg["holding_register_seed"], [0, 65535])

    def test_rejects_invalid_and_unknown_fields(self) -> None:
        for key, value in [
            ("bind_ip", "224.0.0.1"),
            ("bind_ip", "255.255.255.255"),
            ("bind_ip", "not-an-ip"),
            ("port", 0),
            ("port", 65536),
            ("port", True),
            ("unit_id", 0),
            ("unit_id", 248),
            ("allow_write", "false"),
            ("holding_register_seed", []),
            ("holding_register_seed", [1] * 17),
            ("holding_register_seed", [-1]),
            ("holding_register_seed", [65536]),
            ("holding_register_seed", [True]),
            ("max_connections", 0),
            ("max_connections", 101),
            ("response_mode", "drop"),
        ]:
            with self.subTest(key=key, value=value):
                with self.assertRaises(ValueError):
                    validate_server_config(base_config(**{key: value}))

        with self.assertRaises(ValueError):
            validate_server_config({**base_config(), "extra": 1})


class ModbusTcpLoopbackTests(unittest.TestCase):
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
                    framer_name="socket",
                    transport_label="Modbus TCP (MBAP)",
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
                    framer_name="socket",
                    method=method,
                    config=config,
                    health=health,
                    deadline=time.monotonic() + 15.0,
                )
            finally:
                stop.set()
                await asyncio.wait_for(server_task, timeout=5.0)

        return asyncio.run(_inner())

    def test_tcp_readonly_all_and_health(self) -> None:
        cfg = validate_server_config(base_config(allow_write=False))
        health = self._run_suite(cfg, "ALL", health=True)
        self.assertTrue(all(c["passed"] for c in health), health)
        checks = self._run_suite(cfg, "ALL")
        self.assertEqual(len(checks), 6)
        self.assertTrue(all(c["passed"] for c in checks), checks)

    def test_tcp_writable_roundtrip_single_slot(self) -> None:
        cfg = validate_server_config(
            base_config(allow_write=True, max_connections=1, unit_id=5, holding_register_seed=[10, 20, 30])
        )
        checks = self._run_suite(cfg, "WRITE_ROUNDTRIP")
        self.assertEqual(len(checks), 2)
        self.assertTrue(all(c["passed"] for c in checks), checks)

    def test_tcp_fault_modes(self) -> None:
        for mode in ("illegal_function", "slave_busy"):
            with self.subTest(mode=mode):
                cfg = validate_server_config(base_config(response_mode=mode))
                health = self._run_suite(cfg, "ALL", health=True)
                self.assertTrue(all(c["passed"] for c in health), health)
                checks = self._run_suite(cfg, "ALL")
                self.assertTrue(all(c["passed"] for c in checks), checks)

    def test_wrong_unit_id_isolated_and_all_write_fcs_blocked_when_readonly(self) -> None:
        cfg = validate_server_config(
            base_config(unit_id=5, allow_write=False, holding_register_seed=[100, 200, 300, 400])
        )

        async def _inner() -> None:
            stop = asyncio.Event()
            ready_port: asyncio.Future[int] = asyncio.get_running_loop().create_future()

            def on_ready(port: int) -> None:
                if not ready_port.done():
                    ready_port.set_result(port)

            server_task = asyncio.create_task(
                serve_async(
                    cfg,
                    framer_name="socket",
                    transport_label="Modbus TCP (MBAP)",
                    bind_port=0,
                    ready_callback=on_ready,
                    stop_event=stop,
                    install_signals=False,
                )
            )
            try:
                port = await asyncio.wait_for(ready_port, timeout=5.0)
                client = AsyncModbusTcpClient(
                    "127.0.0.1",
                    port=port,
                    framer=FramerType.SOCKET,
                    timeout=2.0,
                    retries=0,
                    reconnect_delay=0,
                )
                self.assertTrue(await client.connect())
                try:
                    # 1. Wrong unit_id must NOT succeed against the configured device.
                    wrong_unit = await client.read_holding_registers(0, count=2, device_id=6)
                    self.assertTrue(wrong_unit.isError())
                    self.assertEqual(getattr(wrong_unit, "exception_code", None), 11)

                    # 2. All write function codes (FC05/06/15/16/22/23) must return 0x01.
                    write_calls = [
                        ("FC05", client.write_coil(0, False, device_id=5)),
                        ("FC06", client.write_register(0, 999, device_id=5)),
                        ("FC15", client.write_coils(0, [False, True], device_id=5)),
                        ("FC16", client.write_registers(0, [999, 888], device_id=5)),
                        (
                            "FC22",
                            client.mask_write_register(
                                address=0, and_mask=0xFFFF, or_mask=0x0001, device_id=5
                            ),
                        ),
                        (
                            "FC23",
                            client.readwrite_registers(
                                read_address=0,
                                read_count=2,
                                write_address=0,
                                values=[999, 888],
                                device_id=5,
                            ),
                        ),
                    ]
                    for label, coro in write_calls:
                        resp = await coro
                        self.assertTrue(resp.isError(), f"{label} succeeded unexpectedly")
                        self.assertEqual(
                            getattr(resp, "exception_code", None),
                            1,
                            f"{label} returned unexpected exception",
                        )

                    # Confirm registers and coils were NOT modified.
                    regs = await client.read_holding_registers(0, count=4, device_id=5)
                    self.assertFalse(regs.isError())
                    self.assertEqual(list(regs.registers), [100, 200, 300, 400])
                    coils = await client.read_coils(0, count=8, device_id=5)
                    self.assertFalse(coils.isError())
                    self.assertEqual(list(coils.bits[:8]), list(DEFAULT_COILS[:8]))
                finally:
                    client.close()
            finally:
                stop.set()
                await asyncio.wait_for(server_task, timeout=5.0)

        asyncio.run(_inner())

    def test_health_remains_valid_after_holding_register_write(self) -> None:
        cfg = validate_server_config(
            base_config(unit_id=3, allow_write=True, holding_register_seed=[100, 200])
        )

        async def _inner() -> None:
            stop = asyncio.Event()
            ready_port: asyncio.Future[int] = asyncio.get_running_loop().create_future()

            def on_ready(port: int) -> None:
                if not ready_port.done():
                    ready_port.set_result(port)

            server_task = asyncio.create_task(
                serve_async(
                    cfg,
                    framer_name="socket",
                    transport_label="Modbus TCP (MBAP)",
                    bind_port=0,
                    ready_callback=on_ready,
                    stop_event=stop,
                    install_signals=False,
                )
            )
            try:
                port = await asyncio.wait_for(ready_port, timeout=5.0)
                client = AsyncModbusTcpClient(
                    "127.0.0.1",
                    port=port,
                    framer=FramerType.SOCKET,
                    timeout=2.0,
                    retries=0,
                    reconnect_delay=0,
                )
                self.assertTrue(await client.connect())
                try:
                    w = await client.write_register(0, 54321, device_id=3)
                    self.assertFalse(w.isError())
                finally:
                    client.close()
                health = await run_verification(
                    host="127.0.0.1",
                    port=port,
                    framer_name="socket",
                    method="ALL",
                    config=cfg,
                    health=True,
                    deadline=time.monotonic() + 10.0,
                )
                self.assertTrue(all(c["passed"] for c in health), health)
                self.assertEqual(health[0]["request"]["function"], "FC04")
            finally:
                stop.set()
                await asyncio.wait_for(server_task, timeout=5.0)

        asyncio.run(_inner())


if __name__ == "__main__":
    unittest.main()
