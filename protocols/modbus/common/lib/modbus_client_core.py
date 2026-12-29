"""Active finite-request Modbus TCP client core backed by unmodified pymodbus."""
from __future__ import annotations

import argparse
import asyncio
import json
import logging
import sys
import time
from typing import Any

from pymodbus import FramerType
from pymodbus.client import AsyncModbusTcpClient
from pymodbus.exceptions import ModbusException

from modbus_config import validate_client_form

EXCEPTION_NAMES: dict[int, str] = {
    1: "Illegal Function",
    2: "Illegal Data Address",
    3: "Illegal Data Value",
    4: "Slave Device Failure",
    5: "Acknowledge",
    6: "Slave Device Busy",
    8: "Memory Parity Error",
    10: "Gateway Path Unavailable",
    11: "Gateway Target Failed to Respond",
}


def suppress_library_logs() -> None:
    for name in ("pymodbus", "pymodbus.logging"):
        logger = logging.getLogger(name)
        logger.handlers.clear()
        logger.addHandler(logging.NullHandler())
        logger.setLevel(logging.CRITICAL + 10)
        logger.propagate = False


async def execute_once(form: dict[str, object]) -> dict[str, object]:
    """Execute one bounded Modbus TCP request and return a structured Attempt dict."""
    host = str(form["host"])
    port = int(form["port"])  # type: ignore[arg-type]
    unit_id = int(form["unit_id"])  # type: ignore[arg-type]
    fc = str(form["function_code"])
    address = int(form["address"])  # type: ignore[arg-type]
    quantity = int(form["quantity"])  # type: ignore[arg-type]
    write_value = form["write_value"]
    timeout_s = max(0.2, int(form["timeout_ms"]) / 1000.0)  # type: ignore[arg-type]

    started = time.monotonic()
    deadline = started + timeout_s
    client = AsyncModbusTcpClient(
        host,
        port=port,
        framer=FramerType.SOCKET,
        timeout=timeout_s,
        retries=0,
        reconnect_delay=0,
    )
    try:
        connected = await asyncio.wait_for(client.connect(), timeout=timeout_s)
        if not connected:
            elapsed_ms = int(round((time.monotonic() - started) * 1000))
            return {
                "responded": False,
                "exception_code": None,
                "exception_name": None,
                "elapsed_ms": elapsed_ms,
                "values": [],
                "error": {
                    "kind": "connect",
                    "message": f"无法连接到 Modbus TCP 目标 {host}:{port}。",
                },
            }

        remaining_s = deadline - time.monotonic()
        if remaining_s <= 0:
            raise asyncio.TimeoutError()

        async def _call() -> Any:
            if fc == "fc01_read_coils":
                return await client.read_coils(address, count=quantity, device_id=unit_id)
            if fc == "fc02_read_discrete_inputs":
                return await client.read_discrete_inputs(address, count=quantity, device_id=unit_id)
            if fc == "fc03_read_holding_registers":
                return await client.read_holding_registers(address, count=quantity, device_id=unit_id)
            if fc == "fc04_read_input_registers":
                return await client.read_input_registers(address, count=quantity, device_id=unit_id)
            if fc == "fc05_write_single_coil":
                return await client.write_coil(address, bool(write_value), device_id=unit_id)
            return await client.write_register(address, int(write_value), device_id=unit_id)  # type: ignore[arg-type]

        resp = await asyncio.wait_for(_call(), timeout=remaining_s)
        elapsed_ms = int(round((time.monotonic() - started) * 1000))

        if resp.isError():
            code = getattr(resp, "exception_code", None)
            if isinstance(code, int) and code > 0:
                exc_name = EXCEPTION_NAMES.get(code, f"Exception 0x{code:02X}")
                return {
                    "responded": True,
                    "exception_code": code,
                    "exception_name": exc_name,
                    "elapsed_ms": elapsed_ms,
                    "values": [],
                    "error": None,
                }
            return {
                "responded": False,
                "exception_code": None,
                "exception_name": None,
                "elapsed_ms": elapsed_ms,
                "values": [],
                "error": {
                    "kind": "protocol",
                    "message": str(resp)[:256],
                },
            }

        values: list[int | bool]
        if fc in ("fc01_read_coils", "fc02_read_discrete_inputs"):
            values = [bool(b) for b in resp.bits[:quantity]]
        elif fc in ("fc03_read_holding_registers", "fc04_read_input_registers"):
            values = [int(r) for r in resp.registers[:quantity]]
        elif fc == "fc05_write_single_coil":
            values = [bool(write_value)]
        else:
            values = [int(write_value)]  # type: ignore[arg-type]

        return {
            "responded": True,
            "exception_code": None,
            "exception_name": None,
            "elapsed_ms": elapsed_ms,
            "values": values,
            "error": None,
        }
    except asyncio.TimeoutError:
        elapsed_ms = int(round((time.monotonic() - started) * 1000))
        return {
            "responded": False,
            "exception_code": None,
            "exception_name": None,
            "elapsed_ms": elapsed_ms,
            "values": [],
            "error": {
                "kind": "timeout",
                "message": f"请求超时（{int(form['timeout_ms'])} ms）。",
            },
        }
    except (OSError, ModbusException) as exc:
        elapsed_ms = int(round((time.monotonic() - started) * 1000))
        return {
            "responded": False,
            "exception_code": None,
            "exception_name": None,
            "elapsed_ms": elapsed_ms,
            "values": [],
            "error": {
                "kind": "transport",
                "message": str(exc)[:256] or "Modbus TCP 传输失败。",
            },
        }
    finally:
        try:
            client.close()
        except Exception:
            pass
        # Yield to the event loop so asyncio flushes the TCP FIN immediately before
        # returning to the caller (critical against max_connections=1 targets).
        await asyncio.sleep(0.01)


async def run_stream_protocol() -> int:
    """Interactive newline-delimited protocol driven by the Rust ContainerExecutor."""
    loop = asyncio.get_running_loop()
    first = await loop.run_in_executor(None, sys.stdin.readline, 65536)
    if not first:
        return 2
    form = validate_client_form(json.loads(first))
    sys.stdout.write("ready\n")
    sys.stdout.flush()

    while True:
        line = await loop.run_in_executor(None, sys.stdin.readline, 65536)
        if not line:
            break
        command = line.strip()
        if not command:
            continue
        if command == "quit":
            break
        if command != "send":
            return 2
        attempt = await execute_once(form)
        sys.stdout.write(json.dumps(attempt, separators=(",", ":"), ensure_ascii=False) + "\n")
        sys.stdout.flush()
    return 0


async def run_batch_once(raw_json: str) -> int:
    form = validate_client_form(json.loads(raw_json))
    count = int(form["count"])  # type: ignore[arg-type]
    interval_s = int(form["interval_ms"]) / 1000.0  # type: ignore[arg-type]
    attempts: list[dict[str, object]] = []
    for idx in range(count):
        attempt = await execute_once(form)
        attempt["number"] = idx + 1
        attempts.append(attempt)
        if idx + 1 < count and interval_s > 0:
            await asyncio.sleep(interval_s)
    received = sum(1 for a in attempts if a["responded"])
    failed = sum(1 for a in attempts if a["error"] is not None)
    summary = {
        "count": count,
        "received": received,
        "failed": failed,
        "attempts": attempts,
    }
    print(json.dumps(summary, separators=(",", ":"), ensure_ascii=False), flush=True)
    return 0 if failed == 0 else 1


def client_main() -> int:
    suppress_library_logs()
    parser = argparse.ArgumentParser(
        description="Active finite-request Modbus TCP client backed by unmodified pymodbus."
    )
    parser.add_argument(
        "--once-json",
        default=None,
        help="Run a finite batch directly from a JSON string and print the summary",
    )
    args = parser.parse_args()
    try:
        if args.once_json is not None:
            return asyncio.run(run_batch_once(args.once_json))
        return asyncio.run(run_stream_protocol())
    except (ValueError, TypeError, json.JSONDecodeError) as exc:
        sys.stderr.write(json.dumps({"error": str(exc)[:512]}) + "\n")
        return 2
