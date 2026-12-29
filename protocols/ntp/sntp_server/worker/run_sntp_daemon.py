"""SNTP Server entrypoint (RFC 4330 SNTPv4 profile over chrony 4.9)."""
from __future__ import annotations

import sys

from ntp_server_core import run_cli


def main(argv: list[str] | None = None) -> int:
    return run_cli("sntp", argv)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
