"""Shared pymodbus async server core for Modbus TCP / RTU-over-TCP / RTU / ASCII."""
from __future__ import annotations

import argparse
import asyncio
import importlib.metadata
import json
import logging
import signal
import sys
import threading
import time
from typing import Any

from pymodbus import FramerType
from pymodbus.constants import ExcCodes
from pymodbus.server import ModbusTcpServer
from pymodbus.simulator import DataType, SimData, SimDevice

from modbus_config import (
    DEFAULT_COILS,
    DEFAULT_DISCRETE_INPUTS,
    DEFAULT_INPUT_REGISTERS,
    FRAMER_NAMES,
    validate_server_config,
)

PRINT_LOCK = threading.Lock()
BOUNDED_TEXT_LEN = 160
WRITE_FUNCTION_CODES = frozenset({5, 6, 15, 16, 22, 23})

FRAMER_MAP: dict[str, FramerType] = {
    "socket": FramerType.SOCKET,
    "rtu": FramerType.RTU,
    "ascii": FramerType.ASCII,
}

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


def emit(event: str, **fields: object) -> None:
    """Emit a single-line structured JSON event on stdout."""
    line = json.dumps(
        {"time_ns": time.time_ns(), "event": event, **fields},
        separators=(",", ":"),
        ensure_ascii=False,
    )
    with PRINT_LOCK:
        print(line, flush=True)


def bounded(value: object, limit: int = BOUNDED_TEXT_LEN) -> str:
    text = str(value)
    return text.encode("utf-8", errors="replace")[:limit].decode("utf-8", errors="replace")


def package_version(name: str, fallback: str) -> str:
    try:
        return importlib.metadata.version(name)
    except importlib.metadata.PackageNotFoundError:
        return fallback


def suppress_library_logs() -> None:
    """Silence noisy pymodbus stderr logging; structured JSON goes to stdout."""
    for name in ("pymodbus", "pymodbus.logging"):
        logger = logging.getLogger(name)
        logger.handlers.clear()
        logger.addHandler(logging.NullHandler())
        logger.setLevel(logging.CRITICAL + 10)
        logger.propagate = False


def build_sim_device(config: dict[str, object], framer_name: str) -> SimDevice:
    unit_id = int(config["unit_id"])  # type: ignore[arg-type]
    allow_write = bool(config["allow_write"])
    seed = [int(v) for v in config["holding_register_seed"]]  # type: ignore[union-attr]
    response_mode = str(config["response_mode"])

    async def action(
        function_code: int,
        _start_address: int,
        address: int,
        count: int,
        _current_registers: list[int],
        set_values: list[int] | list[bool] | None,
    ) -> ExcCodes | None:
        is_write = function_code in WRITE_FUNCTION_CODES or set_values is not None
        if response_mode == "illegal_function":
            emit(
                "modbus_exception",
                framer=framer_name,
                unit_id=unit_id,
                function_code=function_code,
                address=address,
                count=count,
                exception_code=int(ExcCodes.ILLEGAL_FUNCTION),
                reason="response_mode",
            )
            return ExcCodes.ILLEGAL_FUNCTION
        if response_mode == "slave_busy":
            emit(
                "modbus_exception",
                framer=framer_name,
                unit_id=unit_id,
                function_code=function_code,
                address=address,
                count=count,
                exception_code=int(ExcCodes.DEVICE_BUSY),
                reason="response_mode",
            )
            return ExcCodes.DEVICE_BUSY
        if is_write and not allow_write:
            emit(
                "modbus_exception",
                framer=framer_name,
                unit_id=unit_id,
                function_code=function_code,
                address=address,
                count=count,
                exception_code=int(ExcCodes.ILLEGAL_FUNCTION),
                reason="write_disabled",
            )
            return ExcCodes.ILLEGAL_FUNCTION
        emit(
            "modbus_request",
            framer=framer_name,
            unit_id=unit_id,
            function_code=function_code,
            address=address,
            count=count,
            write=is_write,
        )
        return None

    return SimDevice(
        id=unit_id,
        simdata=(
            [SimData(0, values=list(DEFAULT_COILS), datatype=DataType.BITS)],
            [
                SimData(
                    0,
                    values=list(DEFAULT_DISCRETE_INPUTS),
                    datatype=DataType.BITS,
                    readonly=True,
                )
            ],
            [SimData(0, values=seed, datatype=DataType.REGISTERS)],
            [
                SimData(
                    0,
                    values=list(DEFAULT_INPUT_REGISTERS),
                    datatype=DataType.REGISTERS,
                    readonly=True,
                )
            ],
        ),
        action=action,
    )


async def serve_async(
    config: dict[str, object],
    *,
    framer_name: str,
    transport_label: str,
    bind_port: int | None = None,
    ready_callback: Any = None,
    stop_event: asyncio.Event | None = None,
    install_signals: bool = True,
) -> None:
    if framer_name not in FRAMER_MAP:
        raise ValueError(f"unsupported framer: {framer_name!r}; expected one of {FRAMER_NAMES}")
    suppress_library_logs()
    pymodbus_ver = package_version("pymodbus", "3.17.0")
    listen_port = int(config["port"]) if bind_port is None else bind_port  # type: ignore[arg-type]
    max_connections = int(config["max_connections"])  # type: ignore[arg-type]

    def trace_connect(connected: bool) -> None:
        emit(
            "modbus_connect" if connected else "modbus_disconnect",
            framer=framer_name,
            transport=transport_label,
        )

    device = build_sim_device(config, framer_name)
    server = ModbusTcpServer(
        device,
        framer=FRAMER_MAP[framer_name],
        address=(str(config["bind_ip"]), listen_port),
        max_connections=max_connections,
        trace_connect=trace_connect,
    )

    loop = asyncio.get_running_loop()
    internal_stop = asyncio.Event()
    requested_signal: dict[str, int | None] = {"num": None}

    def on_signal(signum: int) -> None:
        requested_signal["num"] = signum
        internal_stop.set()

    installed_signals: list[signal.Signals] = []
    if install_signals:
        for sig in (signal.SIGTERM, signal.SIGINT):
            try:
                loop.add_signal_handler(sig, on_signal, int(sig))
                installed_signals.append(sig)
            except (NotImplementedError, RuntimeError):
                pass

    await server.serve_forever(background=True)
    sockets = getattr(server.transport, "sockets", None) or []
    bound_port = int(sockets[0].getsockname()[1]) if sockets else listen_port

    emit(
        "modbus_ready",
        implementation=f"pymodbus {pymodbus_ver}",
        pymodbus_version=pymodbus_ver,
        framer=framer_name,
        transport=transport_label,
        bound_port=bound_port,
        config=config,
    )
    if ready_callback is not None:
        ready_callback(bound_port)

    try:
        if stop_event is None:
            await internal_stop.wait()
        else:
            wait_internal = asyncio.create_task(internal_stop.wait())
            wait_external = asyncio.create_task(stop_event.wait())
            done, pending = await asyncio.wait(
                {wait_internal, wait_external},
                return_when=asyncio.FIRST_COMPLETED,
            )
            for task in pending:
                task.cancel()
            for task in done:
                _ = task.result()
        if requested_signal["num"] is not None:
            emit("shutdown_requested", signal=requested_signal["num"], framer=framer_name)
    finally:
        for sig in installed_signals:
            try:
                loop.remove_signal_handler(sig)
            except (NotImplementedError, RuntimeError):
                pass
        await server.shutdown()
        emit("modbus_stopped", framer=framer_name, transport=transport_label)


def server_main(framer_name: str, transport_label: str) -> int:
    suppress_library_logs()
    parser = argparse.ArgumentParser(
        description=f"Bounded Modbus {transport_label} worker backed by unmodified pymodbus."
    )
    parser.add_argument(
        "--config-json", required=True, help="Validated Modbus server JSON configuration"
    )
    args = parser.parse_args()
    try:
        config = validate_server_config(json.loads(args.config_json))
        asyncio.run(
            serve_async(
                config,
                framer_name=framer_name,
                transport_label=transport_label,
            )
        )
    except (ValueError, TypeError, OSError, RuntimeError) as exc:
        emit("configuration_error", framer=framer_name, error=bounded(exc, 512))
        return 2
    return 0
