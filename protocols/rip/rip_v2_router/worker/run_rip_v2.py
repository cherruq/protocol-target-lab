#!/usr/bin/env python3
"""RIPv2 Router runtime entrypoint (RFC 2453 over BIRD 2.20.1)."""

from __future__ import annotations

from rip_server_core import run_rip_server

OBSERVER_PORT = 18093


def main() -> int:
    return run_rip_server(rip_version=2, observer_port=OBSERVER_PORT)


if __name__ == "__main__":
    raise SystemExit(main())
