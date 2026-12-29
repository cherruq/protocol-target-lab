#!/usr/bin/env python3
"""Modbus TCP (MBAP) server entrypoint using shared pymodbus core."""
from __future__ import annotations

import sys

from modbus_server_core import server_main


def main() -> int:
    return server_main("socket", "Modbus TCP (MBAP)")


if __name__ == "__main__":
    sys.exit(main())
