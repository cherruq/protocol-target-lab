"""IMAP Server entrypoint (RFC 3501 IMAP4rev1 over Dovecot 2.3.21.1)."""
from __future__ import annotations

import sys

from mail_server_core import run_cli


def main(argv: list[str] | None = None) -> int:
    return run_cli("imap", argv)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
