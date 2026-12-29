#!/usr/bin/env python3
"""Active finite-request Modbus TCP client entrypoint using shared pymodbus core."""
from __future__ import annotations

import sys

from modbus_client_core import client_main


def main() -> int:
    return client_main()


if __name__ == "__main__":
    sys.exit(main())
