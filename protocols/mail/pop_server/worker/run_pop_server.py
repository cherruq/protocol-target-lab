"""POP3 Server entrypoint (RFC 1939 POP3 over Dovecot 2.3.21.1)."""
from __future__ import annotations

import sys

from mail_server_core import run_cli


def main(argv: list[str] | None = None) -> int:
    return run_cli("pop3", argv)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
