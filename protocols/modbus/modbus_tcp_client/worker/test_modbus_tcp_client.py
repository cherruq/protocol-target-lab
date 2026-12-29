"""Unit and loopback tests for Modbus TCP Client."""
from __future__ import annotations

import asyncio
import atexit
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
import zipfile

_PROTOCOL_ROOT = Path(__file__).resolve().parents[2]
_COMMON_LIB = _PROTOCOL_ROOT / "common" / "lib"
_THIRD_PARTY = _PROTOCOL_ROOT / "common" / "image" / "third-party"
if str(_COMMON_LIB) not in sys.path:
    sys.path.insert(0, str(_COMMON_LIB))
_WHEELS = sorted(_THIRD_PARTY.glob("*.whl"))
if _WHEELS:
    _EXTRACT_DIR = tempfile.mkdtemp(prefix="plab-modbus-client-unit-deps-")
    atexit.register(shutil.rmtree, _EXTRACT_DIR, True)
    for _whl in _WHEELS:
        with zipfile.ZipFile(_whl) as _zf:
            _zf.extractall(_EXTRACT_DIR)
    if _EXTRACT_DIR not in sys.path:
        sys.path.insert(0, _EXTRACT_DIR)

from modbus_client_core import execute_once
from modbus_config import validate_client_form, validate_server_config
from modbus_server_core import serve_async


def base_form(**overrides: object) -> dict[str, object]:
    form: dict[str, object] = {
        "host": "127.0.0.1",
        "port": 502,
        "unit_id": 1,
        "function_code": "fc03_read_holding_registers",
        "address": 0,
        "quantity": 4,
        "write_value": 0,
        "timeout_ms": 2000,
        "count": 1,
        "interval_ms": 0,
    }
    form.update(overrides)
    return form


class ModbusTcpClientValidationTests(unittest.TestCase):
    def test_valid_forms(self) -> None:
        self.assertEqual(validate_client_form(base_form())["port"], 502)
        coil = validate_client_form(
            base_form(function_code="fc05_write_single_coil", write_value=True)
        )
        self.assertIs(coil["write_value"], True)
        reg = validate_client_form(
            base_form(function_code="fc06_write_single_register", write_value=4242)
        )
        self.assertEqual(reg["write_value"], 4242)

    def test_rejects_invalid_and_unknown_fields(self) -> None:
        for key, value in [
            ("host", ""),
            ("host", "0.0.0.0"),
            ("host", "224.0.0.1"),
            ("host", "http://127.0.0.1"),
            ("port", 0),
            ("port", 65536),
            ("unit_id", 0),
            ("unit_id", 248),
            ("function_code", "fc16_write_multiple"),
            ("address", -1),
            ("address", 65536),
            ("quantity", 0),
            ("quantity", 126),
            ("timeout_ms", 199),
            ("timeout_ms", 15001),
            ("count", 0),
            ("count", 101),
            ("interval_ms", -1),
            ("interval_ms", 5001),
        ]:
            with self.subTest(key=key, value=value):
                with self.assertRaises(ValueError):
                    validate_client_form(base_form(**{key: value}))

        with self.assertRaises(ValueError):
            validate_client_form(base_form(function_code="fc05_write_single_coil", write_value=1))
        with self.assertRaises(ValueError):
            validate_client_form(
                base_form(function_code="fc06_write_single_register", write_value=True)
            )
        with self.assertRaises(ValueError):
            validate_client_form(base_form(address=65530, quantity=10))
        with self.assertRaises(ValueError):
            validate_client_form({**base_form(), "extra": 1})


class ModbusTcpClientLoopbackTests(unittest.TestCase):
    def test_client_reads_writes_and_reports_exceptions(self) -> None:
        server_cfg = validate_server_config(
            {
                "bind_ip": "127.0.0.1",
                "port": 502,
                "unit_id": 1,
                "allow_write": True,
                "holding_register_seed": [100, 200, 300, 400],
                "max_connections": 4,
                "response_mode": "normal",
            }
        )

        async def _inner():
            stop = asyncio.Event()
            ready_port: asyncio.Future[int] = asyncio.get_running_loop().create_future()

            def on_ready(port: int) -> None:
                if not ready_port.done():
                    ready_port.set_result(port)

            server_task = asyncio.create_task(
                serve_async(
                    server_cfg,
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
                fc03 = await execute_once(validate_client_form(base_form(port=port)))
                self.assertTrue(fc03["responded"])
                self.assertEqual(fc03["values"], [100, 200, 300, 400])
                self.assertIsNone(fc03["exception_code"])

                fc06 = await execute_once(
                    validate_client_form(
                        base_form(
                            port=port,
                            function_code="fc06_write_single_register",
                            address=1,
                            write_value=999,
                        )
                    )
                )
                self.assertTrue(fc06["responded"])
                self.assertEqual(fc06["values"], [999])

                fc03_after = await execute_once(validate_client_form(base_form(port=port)))
                self.assertEqual(fc03_after["values"], [100, 999, 300, 400])

                fc05 = await execute_once(
                    validate_client_form(
                        base_form(
                            port=port,
                            function_code="fc05_write_single_coil",
                            address=1,
                            write_value=True,
                        )
                    )
                )
                self.assertTrue(fc05["responded"])
                self.assertEqual(fc05["values"], [True])

                fc01 = await execute_once(
                    validate_client_form(
                        base_form(
                            port=port,
                            function_code="fc01_read_coils",
                            address=0,
                            quantity=2,
                        )
                    )
                )
                self.assertEqual(fc01["values"], [True, True])

                oor = await execute_once(
                    validate_client_form(base_form(port=port, address=500, quantity=1))
                )
                self.assertTrue(oor["responded"])
                self.assertEqual(oor["exception_code"], 2)
                self.assertEqual(oor["exception_name"], "Illegal Data Address")
            finally:
                stop.set()
                await asyncio.wait_for(server_task, timeout=5.0)

        asyncio.run(_inner())


if __name__ == "__main__":
    unittest.main()
