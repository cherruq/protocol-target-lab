"""NTP Client worker entrypoint (ntplib 0.4.0, NTP v2/v3/v4)."""
from __future__ import annotations

from ntp_client_core import run_worker


def main() -> int:
    return run_worker("ntp", (2, 3, 4))


if __name__ == "__main__":
    raise SystemExit(main())
