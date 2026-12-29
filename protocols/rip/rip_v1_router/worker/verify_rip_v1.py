#!/usr/bin/env python3
"""RIPv1 Router verification peer entrypoint (RFC 1058)."""

from __future__ import annotations

from rip_verify import run_rip_verify

OBSERVER_PORT = 18092


def main() -> int:
    return run_rip_verify(rip_version=1, default_observer_port=OBSERVER_PORT)


if __name__ == "__main__":
    raise SystemExit(main())
