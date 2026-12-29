#!/usr/bin/env python3
"""Independent bounded Modbus verification client backed by unmodified pymodbus."""
from __future__ import annotations

import argparse
import asyncio
import json
import logging
import signal
import sys
import time
from typing import Any

from pymodbus import FramerType
from pymodbus.client import AsyncModbusTcpClient
from pymodbus.exceptions import ModbusException

from modbus_config import (
    DEFAULT_COILS,
    DEFAULT_DISCRETE_INPUTS,
    DEFAULT_INPUT_REGISTERS,
    FRAMER_NAMES,
    validate_server_config,
)

METHODS = ("READ_REGISTERS", "EXCEPTION_CHECK", "WRITE_ROUNDTRIP", "ALL")
DEADLINE_SECONDS = 30.0
FRAMER_MAP: dict[str, FramerType] = {
    "socket": FramerType.SOCKET,
    "rtu": FramerType.RTU,
    "ascii": FramerType.ASCII,
}
OUT_OF_RANGE_ADDRESS = 500


class Parser(argparse.ArgumentParser):
    def error(self, message: str) -> None:
        raise ValueError(message)


def suppress_library_logs() -> None:
    for name in ("pymodbus", "pymodbus.logging"):
        logger = logging.getLogger(name)
        logger.handlers.clear()
        logger.addHandler(logging.NullHandler())
        logger.setLevel(logging.CRITICAL + 10)
        logger.propagate = False


def remaining(deadline: float) -> float:
    left = deadline - time.monotonic()
    if left <= 0:
        raise TimeoutError("overall Modbus verification deadline exceeded (30 seconds)")
    return min(4.0, left)


def expected_mode_exception(response_mode: str) -> int | None:
    if response_mode == "illegal_function":
        return 1
    if response_mode == "slave_busy":
        return 6
    return None


async def with_client(
    host: str,
    port: int,
    framer_name: str,
    deadline: float,
    operation,
) -> Any:
    """Connect an AsyncModbusTcpClient with brief transient retry for single-slot teardown."""
    # Workaround: immediately after closing a connection on max_connections=1, the server's
    # previous asyncio transport may take a few milliseconds to unregister before the next
    # connect arrives and is accepted. Disable AsyncModbusTcpClient's hidden reconnect loop
    # (reconnect_delay=0), keep each connect/request attempt shorter than the retry budget
    # so transient single-slot refusals actually retry, and yield briefly after close().
    retry_until = min(deadline, time.monotonic() + 2.5)
    delay = 0.03
    last_error: Exception | None = None
    while True:
        attempt_timeout = min(0.8, remaining(deadline))
        client = AsyncModbusTcpClient(
            host,
            port=port,
            framer=FRAMER_MAP[framer_name],
            timeout=attempt_timeout,
            retries=0,
            reconnect_delay=0,
        )
        try:
            connected = await asyncio.wait_for(client.connect(), timeout=attempt_timeout)
            if not connected:
                raise ConnectionError(f"failed to connect to {host}:{port}")
            return await asyncio.wait_for(operation(client), timeout=attempt_timeout)
        except (OSError, ModbusException, asyncio.TimeoutError) as exc:
            last_error = exc
            if time.monotonic() >= retry_until:
                raise
        finally:
            try:
                client.close()
            except Exception:
                pass
            await asyncio.sleep(0.01)
        await asyncio.sleep(delay)
        delay = min(0.1, delay * 1.5)
    assert last_error is not None
    raise last_error


async def run_check(
    name: str,
    request_summary: dict[str, object],
    coro_factory,
) -> dict[str, object]:
    started = time.monotonic()
    result: dict[str, object] = {
        "name": name,
        "passed": False,
        "request": request_summary,
        "response": {},
    }
    try:
        result["response"] = await coro_factory()
        result["passed"] = True
    except Exception as exc:
        msg = str(exc) or type(exc).__name__
        result["error"] = msg[:512]
    result["seconds"] = round(time.monotonic() - started, 6)
    return result


async def check_health(
    host: str, port: int, framer_name: str, config: dict[str, object], deadline: float
) -> dict[str, object]:
    unit_id = int(config["unit_id"])  # type: ignore[arg-type]
    expected_ir0 = DEFAULT_INPUT_REGISTERS[0]
    response_mode = str(config["response_mode"])
    mode_exc = expected_mode_exception(response_mode)

    # Probe read-only Input Register 0 (FC04) rather than writable Holding Register 0 (FC03)
    # so health remains invariant after legitimate writes when allow_write=true.
    async def _run() -> dict[str, object]:
        async def _op(client: AsyncModbusTcpClient) -> dict[str, object]:
            resp = await client.read_input_registers(0, count=1, device_id=unit_id)
            if mode_exc is not None:
                if not resp.isError():
                    raise ValueError(
                        f"health FC04 expected exception 0x{mode_exc:02X} under {response_mode}, got normal response"
                    )
                code = int(getattr(resp, "exception_code", -1))
                if code != mode_exc:
                    raise ValueError(
                        f"health FC04 expected exception 0x{mode_exc:02X}, got 0x{code:02X}"
                    )
                return {
                    "framer": framer_name,
                    "unit_id": unit_id,
                    "response_mode": response_mode,
                    "exception_code": code,
                }
            if resp.isError():
                raise ValueError(
                    f"health FC04 returned Modbus exception 0x{int(getattr(resp, 'exception_code', -1)):02X}"
                )
            regs = list(resp.registers)
            if regs != [expected_ir0]:
                raise ValueError(f"health FC04 expected [{expected_ir0}], got {regs}")
            return {
                "framer": framer_name,
                "unit_id": unit_id,
                "response_mode": response_mode,
                "input_register_0": regs[0],
            }

        return await with_client(host, port, framer_name, deadline, _op)

    return await run_check(
        f"HEALTH/{framer_name}",
        {
            "function": "FC04",
            "host": host,
            "port": port,
            "framer": framer_name,
            "unit_id": unit_id,
            "address": 0,
            "quantity": 1,
        },
        _run,
    )


async def check_read_registers(
    host: str, port: int, framer_name: str, config: dict[str, object], deadline: float
) -> list[dict[str, object]]:
    unit_id = int(config["unit_id"])  # type: ignore[arg-type]
    seed = [int(v) for v in config["holding_register_seed"]]  # type: ignore[union-attr]
    response_mode = str(config["response_mode"])
    mode_exc = expected_mode_exception(response_mode)

    specs = [
        ("FC01/read_coils", "FC01", 0, 8, list(DEFAULT_COILS[:8])),
        ("FC02/read_discrete_inputs", "FC02", 0, 8, list(DEFAULT_DISCRETE_INPUTS[:8])),
        ("FC03/read_holding_registers", "FC03", 0, len(seed), seed),
        (
            "FC04/read_input_registers",
            "FC04",
            0,
            len(DEFAULT_INPUT_REGISTERS),
            list(DEFAULT_INPUT_REGISTERS),
        ),
    ]

    checks: list[dict[str, object]] = []
    for name, fc, addr, qty, expected in specs:

        async def _run(
            _fc: str = fc, _addr: int = addr, _qty: int = qty, _expected: Any = expected
        ) -> dict[str, object]:
            async def _op(client: AsyncModbusTcpClient) -> dict[str, object]:
                if _fc == "FC01":
                    resp = await client.read_coils(_addr, count=_qty, device_id=unit_id)
                elif _fc == "FC02":
                    resp = await client.read_discrete_inputs(_addr, count=_qty, device_id=unit_id)
                elif _fc == "FC03":
                    resp = await client.read_holding_registers(_addr, count=_qty, device_id=unit_id)
                else:
                    resp = await client.read_input_registers(_addr, count=_qty, device_id=unit_id)

                if mode_exc is not None:
                    if not resp.isError():
                        raise ValueError(
                            f"{_fc} expected exception 0x{mode_exc:02X} under {response_mode}, got normal response"
                        )
                    code = int(getattr(resp, "exception_code", -1))
                    if code != mode_exc:
                        raise ValueError(
                            f"{_fc} expected exception 0x{mode_exc:02X}, got 0x{code:02X}"
                        )
                    return {
                        "function": _fc,
                        "framer": framer_name,
                        "unit_id": unit_id,
                        "response_mode": response_mode,
                        "exception_code": code,
                    }

                if resp.isError():
                    raise ValueError(
                        f"{_fc} returned unexpected Modbus exception 0x{int(getattr(resp, 'exception_code', -1)):02X}"
                    )
                if _fc in ("FC01", "FC02"):
                    actual = list(resp.bits[:_qty])
                else:
                    actual = list(resp.registers)
                if actual != _expected:
                    raise ValueError(f"{_fc} expected {_expected!r}, got {actual!r}")
                return {
                    "function": _fc,
                    "framer": framer_name,
                    "unit_id": unit_id,
                    "address": _addr,
                    "quantity": _qty,
                    "values": actual,
                }

            return await with_client(host, port, framer_name, deadline, _op)

        checks.append(
            await run_check(
                name,
                {
                    "function": fc,
                    "framer": framer_name,
                    "unit_id": unit_id,
                    "address": addr,
                    "quantity": qty,
                    "response_mode": response_mode,
                },
                _run,
            )
        )
    return checks


async def check_exceptions(
    host: str, port: int, framer_name: str, config: dict[str, object], deadline: float
) -> list[dict[str, object]]:
    unit_id = int(config["unit_id"])  # type: ignore[arg-type]
    allow_write = bool(config["allow_write"])
    response_mode = str(config["response_mode"])
    mode_exc = expected_mode_exception(response_mode)

    checks: list[dict[str, object]] = []

    async def _run_oor() -> dict[str, object]:
        async def _op(client: AsyncModbusTcpClient) -> dict[str, object]:
            resp = await client.read_holding_registers(
                OUT_OF_RANGE_ADDRESS, count=1, device_id=unit_id
            )
            if not resp.isError():
                raise ValueError(
                    f"out-of-range read at address {OUT_OF_RANGE_ADDRESS} succeeded unexpectedly"
                )
            code = int(getattr(resp, "exception_code", -1))
            if code != 2:
                raise ValueError(
                    f"out-of-range read expected exception 0x02 (Illegal Data Address), got 0x{code:02X}"
                )
            return {
                "address": OUT_OF_RANGE_ADDRESS,
                "exception_code": code,
                "exception_name": "Illegal Data Address",
            }

        return await with_client(host, port, framer_name, deadline, _op)

    checks.append(
        await run_check(
            "EXCEPTION/illegal-data-address-0x02",
            {
                "function": "FC03",
                "framer": framer_name,
                "unit_id": unit_id,
                "address": OUT_OF_RANGE_ADDRESS,
                "quantity": 1,
                "expected_exception": 2,
            },
            _run_oor,
        )
    )

    if not allow_write or mode_exc is not None:
        expected_write_exc = mode_exc if mode_exc is not None else 1

        async def _run_write_rejected() -> dict[str, object]:
            async def _op(client: AsyncModbusTcpClient) -> dict[str, object]:
                resp = await client.write_register(0, 1234, device_id=unit_id)
                if not resp.isError():
                    raise ValueError(
                        "FC06 write succeeded when writes should be rejected"
                    )
                code = int(getattr(resp, "exception_code", -1))
                if code != expected_write_exc:
                    raise ValueError(
                        f"rejected FC06 expected exception 0x{expected_write_exc:02X}, got 0x{code:02X}"
                    )
                return {
                    "address": 0,
                    "allow_write": allow_write,
                    "response_mode": response_mode,
                    "exception_code": code,
                }

            return await with_client(host, port, framer_name, deadline, _op)

        checks.append(
            await run_check(
                f"EXCEPTION/write-rejected-0x{expected_write_exc:02X}",
                {
                    "function": "FC06",
                    "framer": framer_name,
                    "unit_id": unit_id,
                    "address": 0,
                    "value": 1234,
                    "expected_exception": expected_write_exc,
                },
                _run_write_rejected,
            )
        )

    return checks


async def check_write_roundtrip(
    host: str, port: int, framer_name: str, config: dict[str, object], deadline: float
) -> list[dict[str, object]]:
    unit_id = int(config["unit_id"])  # type: ignore[arg-type]
    seed = [int(v) for v in config["holding_register_seed"]]  # type: ignore[union-attr]
    checks: list[dict[str, object]] = []

    # Read original ONCE before any mutation so retries never capture a mutated value,
    # and run each PDU with its own timeout budget so slow RTU/ASCII frames cannot exhaust
    # a single shared sub-second timeout. Always restore original in `finally` via a fresh
    # connection if needed.
    async def _run_coil() -> dict[str, object]:
        async def _read_coil(client: AsyncModbusTcpClient) -> bool:
            resp = await client.read_coils(0, count=1, device_id=unit_id)
            if resp.isError():
                raise ValueError(
                    f"pre-write FC01 failed: 0x{int(getattr(resp, 'exception_code', -1)):02X}"
                )
            return bool(resp.bits[0])

        original = await with_client(host, port, framer_name, deadline, _read_coil)
        toggled = not original
        mutated = False
        try:
            async def _write_coil(client: AsyncModbusTcpClient) -> None:
                w = await client.write_coil(0, toggled, device_id=unit_id)
                if w.isError():
                    raise ValueError(
                        f"FC05 write_coil failed: 0x{int(getattr(w, 'exception_code', -1)):02X}"
                    )

            mutated = True
            await with_client(host, port, framer_name, deadline, _write_coil)
            after = await with_client(host, port, framer_name, deadline, _read_coil)
            if after != toggled:
                raise ValueError(f"FC01 readback expected {toggled}, got {after!r}")
        finally:
            if mutated:
                async def _restore_coil(client: AsyncModbusTcpClient) -> None:
                    restore = await client.write_coil(0, original, device_id=unit_id)
                    if restore.isError():
                        raise ValueError("failed to restore original coil value")

                await with_client(host, port, framer_name, deadline, _restore_coil)

        verify_restored = await with_client(host, port, framer_name, deadline, _read_coil)
        if verify_restored != original:
            raise ValueError("coil value was not restored to original state")
        return {
            "address": 0,
            "original": original,
            "written": toggled,
            "restored": original,
        }

    checks.append(
        await run_check(
            "WRITE_ROUNDTRIP/fc05-coil-restore",
            {"function": "FC05", "framer": framer_name, "unit_id": unit_id, "address": 0},
            _run_coil,
        )
    )

    async def _run_register() -> dict[str, object]:
        async def _read_reg(client: AsyncModbusTcpClient) -> int:
            resp = await client.read_holding_registers(0, count=1, device_id=unit_id)
            if resp.isError():
                raise ValueError(
                    f"pre-write FC03 failed: 0x{int(getattr(resp, 'exception_code', -1)):02X}"
                )
            return int(resp.registers[0])

        original = await with_client(host, port, framer_name, deadline, _read_reg)
        new_val = (original + 777) % 65536
        if new_val == original:
            new_val = (original + 1) % 65536
        mutated = False
        try:
            async def _write_reg(client: AsyncModbusTcpClient) -> None:
                w = await client.write_register(0, new_val, device_id=unit_id)
                if w.isError():
                    raise ValueError(
                        f"FC06 write_register failed: 0x{int(getattr(w, 'exception_code', -1)):02X}"
                    )

            mutated = True
            await with_client(host, port, framer_name, deadline, _write_reg)
            after = await with_client(host, port, framer_name, deadline, _read_reg)
            if after != new_val:
                raise ValueError(f"FC03 readback expected {new_val}, got {after!r}")
        finally:
            if mutated:
                async def _restore_reg(client: AsyncModbusTcpClient) -> None:
                    restore = await client.write_register(0, original, device_id=unit_id)
                    if restore.isError():
                        raise ValueError("failed to restore original holding register value")

                await with_client(host, port, framer_name, deadline, _restore_reg)

        verify_restored = await with_client(host, port, framer_name, deadline, _read_reg)
        if verify_restored != original:
            raise ValueError("holding register value was not restored to original state")
        return {
            "address": 0,
            "seed_value": seed[0],
            "original": original,
            "written": new_val,
            "restored": original,
        }

    checks.append(
        await run_check(
            "WRITE_ROUNDTRIP/fc06-holding-register-restore",
            {"function": "FC06", "framer": framer_name, "unit_id": unit_id, "address": 0},
            _run_register,
        )
    )
    return checks


async def run_verification(
    *,
    host: str,
    port: int,
    framer_name: str,
    method: str,
    config: dict[str, object],
    health: bool,
    deadline: float,
) -> list[dict[str, object]]:
    if health:
        return [await check_health(host, port, framer_name, config, deadline)]

    allow_write = bool(config["allow_write"])
    response_mode = str(config["response_mode"])
    if method == "WRITE_ROUNDTRIP" and (not allow_write or response_mode != "normal"):
        raise ValueError(
            "WRITE_ROUNDTRIP requires allow_write=true and response_mode='normal'"
        )

    checks: list[dict[str, object]] = []
    if method in ("READ_REGISTERS", "ALL"):
        checks.extend(await check_read_registers(host, port, framer_name, config, deadline))
    if method in ("EXCEPTION_CHECK", "ALL"):
        checks.extend(await check_exceptions(host, port, framer_name, config, deadline))
    if method == "WRITE_ROUNDTRIP":
        checks.extend(await check_write_roundtrip(host, port, framer_name, config, deadline))
    return checks


def main() -> int:
    suppress_library_logs()
    started = time.monotonic()
    deadline = started + DEADLINE_SECONDS
    report: dict[str, object] = {"passed": False, "checks": []}

    def _timeout(_signum: int, _frame: object) -> None:
        raise TimeoutError("overall Modbus verification deadline exceeded (30 seconds)")

    signal.signal(signal.SIGALRM, _timeout)
    signal.alarm(int(DEADLINE_SECONDS))
    try:
        parser = Parser(description=__doc__)
        parser.add_argument("--framer", choices=FRAMER_NAMES, required=True)
        parser.add_argument("--host", required=True)
        parser.add_argument("--port", type=int, required=True)
        parser.add_argument("--method", choices=METHODS, default="ALL")
        parser.add_argument("--path", required=True)
        parser.add_argument("--config-json", required=True)
        parser.add_argument("--health", action="store_true")
        args = parser.parse_args()
        config = validate_server_config(json.loads(args.config_json))
        if not (1 <= args.port <= 65535):
            raise ValueError("port must be between 1 and 65535")
        if not args.path.strip():
            raise ValueError("path must be non-empty")

        checks = asyncio.run(
            run_verification(
                host=args.host,
                port=args.port,
                framer_name=args.framer,
                method=args.method,
                config=config,
                health=args.health,
                deadline=deadline,
            )
        )
        report["checks"] = checks
    except Exception as exc:
        report["error"] = str(exc)[:512]
    finally:
        signal.alarm(0)

    checks_list: list[Any] = report["checks"]  # type: ignore[assignment]
    passed_count = sum(1 for c in checks_list if c.get("passed"))
    report["summary"] = {
        "total": len(checks_list),
        "passed": passed_count,
        "failed": len(checks_list) - passed_count,
    }
    report["passed"] = (
        bool(checks_list) and passed_count == len(checks_list) and "error" not in report
    )
    report["seconds"] = round(time.monotonic() - started, 6)
    raw = json.dumps(report, separators=(",", ":"), allow_nan=False)
    if len(raw.encode("utf-8")) > 524288:
        report = {
            "passed": False,
            "checks": [],
            "summary": report["summary"],
            "seconds": report["seconds"],
            "error": "client report exceeds 512 KiB",
        }
        raw = json.dumps(report, separators=(",", ":"))
    print(raw, flush=True)
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
