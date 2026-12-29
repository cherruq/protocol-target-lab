#!/usr/bin/env python3
"""RIPv1 Router runtime entrypoint (RFC 1058 over BIRD 2.20.1)."""

from __future__ import annotations

from rip_server_core import run_rip_server

OBSERVER_PORT = 18092


def main() -> int:
    return run_rip_server(rip_version=1, observer_port=OBSERVER_PORT)


if __name__ == "__main__":
    raise SystemExit(main())
