"""Unit tests for IMAP Server configuration, Dovecot rendering, and supervision."""
from __future__ import annotations

import io
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

_PROTOCOL_ROOT = Path(__file__).resolve().parents[2]
_COMMON_LIB = _PROTOCOL_ROOT / "common" / "lib"
if str(_COMMON_LIB) not in sys.path:
    sys.path.insert(0, str(_COMMON_LIB))

from mail_config import prepare_runtime_dir, render_dovecot_conf, validate_config
from mail_server_core import run_daemon
import mail_verify


def base_imap_config(**overrides: object) -> dict[str, object]:
    cfg: dict[str, object] = {
        "bind_ip": "127.0.0.1",
        "port": 143,
        "tls_enabled": False,
        "tls_port": 993,
        "username": "labmail",
        "password": "imap-secret-pw",
        "allow_mailbox_write": False,
        "max_connections": 32,
    }
    cfg.update(overrides)
    return cfg


class ImapServerTests(unittest.TestCase):
    def test_valid_config_and_dovecot_conf_rendering(self) -> None:
        cfg = validate_config(
            base_imap_config(port=11143, tls_enabled=True, tls_port=11993, max_connections=24),
            "imap",
        )
        conf = render_dovecot_conf(
            cfg,
            "imap",
            workdir="/tmp/plab-mail-imap",
            cert_path="/tmp/lab.crt",
            key_path="/tmp/lab.key",
        )
        self.assertIn("protocols = imap\n", conf)
        self.assertIn("ssl = yes\n", conf)
        self.assertIn("port = 11143\n", conf)
        self.assertIn("port = 11993\n", conf)
        self.assertIn("mail_max_userip_connections = 24\n", conf)
        self.assertIn("mailbox Archive {\n", conf)
        self.assertIn("mail_plugins = $mail_plugins acl\n", conf)
        self.assertNotIn("imap-secret-pw", conf)

        for bad_user in (".", "..", "-user", ".hidden", "bad:user"):
            with self.assertRaises(ValueError, msg=bad_user):
                validate_config(base_imap_config(username=bad_user), "imap")

    def test_prepare_runtime_dir_seeds_inbox_and_archive(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp) / "imap-work"
            cfg = base_imap_config(allow_mailbox_write=True)
            conf_path = prepare_runtime_dir(cfg, "imap", workdir=work)
            self.assertTrue(conf_path.is_file())
            maildir = work / "mail" / "labmail" / "Maildir"
            self.assertEqual(len(list((maildir / "cur").iterdir())), 2)
            self.assertEqual(len(list((maildir / ".Archive" / "cur").iterdir())), 1)
            self.assertEqual((maildir / "subscriptions").read_text(encoding="utf-8"), "Archive\n")

    def test_daemon_fails_fast_and_scrubs_secret_in_logs(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fake = Path(tmp) / "fake-dovecot"
            fake.write_text(
                "#!/bin/sh\necho 'imap error with imap-secret-pw visible'\nexit 5\n",
                encoding="utf-8",
            )
            os.chmod(fake, 0o755)
            work = Path(tmp) / "work"
            buf = io.StringIO()
            with mock.patch.object(sys, "stdout", buf):
                rc = run_daemon(
                    "imap",
                    base_imap_config(allow_mailbox_write=True),
                    dovecot_path=str(fake),
                    workdir=str(work),
                )
            self.assertEqual(rc, 5)
            output = buf.getvalue()
            self.assertNotIn("imap-secret-pw", output)
            self.assertIn("[REDACTED]", output)

    def test_verify_rejects_wrong_path_and_invalid_method(self) -> None:
        cfg_json = json.dumps(base_imap_config())
        for extra in (
            ["--method", "LIST_RETR", "--path", "imap"],
            ["--method", "ALL", "--path", "pop3"],
            ["--method", "TLS", "--path", "imap"],
            ["--method", "WRITE_ROUNDTRIP", "--path", "imap"],
        ):
            buf = io.StringIO()
            with mock.patch.object(sys, "stdout", buf):
                rc = mail_verify.main(
                    [
                        "--profile",
                        "imap",
                        "--host",
                        "127.0.0.1",
                        "--port",
                        "11143",
                        "--config-json",
                        cfg_json,
                        *extra,
                    ]
                )
            self.assertEqual(rc, 1)
            report = json.loads(buf.getvalue())
            self.assertFalse(report["passed"])
            self.assertNotIn("imap-secret-pw", buf.getvalue())


if __name__ == "__main__":
    unittest.main()
