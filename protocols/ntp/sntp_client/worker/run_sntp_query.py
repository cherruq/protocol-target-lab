"""SNTP Client worker entrypoint (ntplib 0.4.0, RFC 4330 SNTP v3/v4)."""
from __future__ import annotations

from ntp_client_core import run_worker


def main() -> int:
    return run_worker("sntp", (3, 4))


if __name__ == "__main__":
    raise SystemExit(main())
