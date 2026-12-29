"""Unit tests for POP3 Server configuration, Dovecot rendering, and supervision."""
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

from mail_config import (
    prepare_runtime_dir,
    render_dovecot_conf,
    render_passwd_file,
    validate_config,
)
from mail_server_core import build_dovecot_argv, run_daemon, scrub_secret
import mail_verify


def base_pop3_config(**overrides: object) -> dict[str, object]:
    cfg: dict[str, object] = {
        "bind_ip": "127.0.0.1",
        "port": 110,
        "tls_enabled": False,
        "tls_port": 995,
        "username": "labmail",
        "password": "labpass-secret",
        "allow_mailbox_write": False,
        "max_connections": 32,
    }
    cfg.update(overrides)
    return cfg


class PopServerTests(unittest.TestCase):
    def test_valid_config_and_dovecot_conf_rendering(self) -> None:
        cfg = validate_config(
            base_pop3_config(port=11110, tls_enabled=True, tls_port=11995, max_connections=16),
            "pop3",
        )
        conf = render_dovecot_conf(
            cfg,
            "pop3",
            workdir="/tmp/plab-mail-test",
            cert_path="/tmp/lab.crt",
            key_path="/tmp/lab.key",
        )
        self.assertIn("protocols = pop3\n", conf)
        self.assertIn("ssl = yes\n", conf)
        self.assertIn("ssl_cert = </tmp/lab.crt\n", conf)
        self.assertIn("ssl_key = </tmp/lab.key\n", conf)
        self.assertIn("disable_plaintext_auth = no\n", conf)
        self.assertIn("mail_max_userip_connections = 16\n", conf)
        self.assertIn("process_limit = 16\n", conf)
        self.assertIn("port = 11110\n", conf)
        self.assertIn("port = 11995\n", conf)
        self.assertIn("chroot =\n", conf)
        self.assertIn("mail_plugins = $mail_plugins acl\n", conf)
        self.assertNotIn("labpass-secret", conf)

        writable_conf = render_dovecot_conf(
            base_pop3_config(tls_enabled=False, allow_mailbox_write=True),
            "pop3",
            workdir="/tmp/plab-mail-test",
        )
        self.assertIn("ssl = no\n", writable_conf)
        self.assertIn("port = 0\n", writable_conf)
        self.assertNotIn("mail_plugins = $mail_plugins acl", writable_conf)

    def test_rejects_invalid_and_injection_configs(self) -> None:
        for bad in [
            base_pop3_config(bind_ip="224.0.0.1"),
            base_pop3_config(bind_ip="255.255.255.255"),
            base_pop3_config(bind_ip=" 127.0.0.1 "),
            base_pop3_config(port=0),
            base_pop3_config(port=65536),
            base_pop3_config(port=True),
            base_pop3_config(tls_enabled="true"),
            base_pop3_config(tls_enabled=True, port=11110, tls_port=11110),
            base_pop3_config(tls_port=0),
            base_pop3_config(username=""),
            base_pop3_config(username="."),
            base_pop3_config(username=".."),
            base_pop3_config(username="-user"),
            base_pop3_config(username="_user"),
            base_pop3_config(username=".dot"),
            base_pop3_config(username="bad:user"),
            base_pop3_config(username="bad user"),
            base_pop3_config(password=""),
            base_pop3_config(password="bad:pass"),
            base_pop3_config(password="bad pass"),
            base_pop3_config(password="bad\npass"),
            base_pop3_config(allow_mailbox_write="false"),
            base_pop3_config(max_connections=0),
            base_pop3_config(max_connections=129),
            {**base_pop3_config(), "unknown": 1},
        ]:
            with self.assertRaises(ValueError, msg=str(bad)):
                validate_config(bad, "pop3")

        # When tls_enabled is False, equal port and tls_port is allowed.
        ok = validate_config(base_pop3_config(tls_enabled=False, port=11110, tls_port=11110), "pop3")
        self.assertEqual(ok["port"], 11110)

        # Invalid-auth sentinel never embeds the configured password
        for pw in ("labpass", "plab-invalid-auth-probe-1"):
            wrong = mail_verify._wrong_password(pw)
            self.assertNotEqual(wrong, pw)
            self.assertNotIn(pw, wrong)

    def test_prepare_runtime_dir_seeds_maildir_and_passwd(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp) / "mail-work"
            cfg = base_pop3_config(allow_mailbox_write=False)
            conf_path = prepare_runtime_dir(cfg, "pop3", workdir=work)
            self.assertTrue(conf_path.is_file())
            inbox_cur = work / "mail" / "labmail" / "Maildir" / "cur"
            self.assertEqual(len(list(inbox_cur.iterdir())), 2)
            self.assertEqual(
                (work / "passwd").read_text(encoding="utf-8"),
                render_passwd_file("labmail", "labpass-secret"),
            )
            self.assertEqual((work / "global-acls").read_text(encoding="utf-8"), "* owner lrw\n")
            # Restore write bit on tempdir before TemporaryDirectory cleanup removes it.
            for root, dirs, files in os.walk(work):
                os.chmod(root, 0o700)
                for d in dirs:
                    os.chmod(os.path.join(root, d), 0o700)
                for f in files:
                    os.chmod(os.path.join(root, f), 0o600)

    def test_daemon_fails_fast_and_scrubs_secret_in_logs(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            fake = Path(tmp) / "fake-dovecot"
            fake.write_text(
                "#!/bin/sh\necho 'auth error with labpass-secret leaked'\nexit 9\n",
                encoding="utf-8",
            )
            os.chmod(fake, 0o755)
            work = Path(tmp) / "work"
            buf = io.StringIO()
            with mock.patch.object(sys, "stdout", buf):
                rc = run_daemon(
                    "pop3",
                    base_pop3_config(allow_mailbox_write=True),
                    dovecot_path=str(fake),
                    workdir=str(work),
                )
            self.assertEqual(rc, 9)
            output = buf.getvalue()
            self.assertNotIn("labpass-secret", output)
            self.assertIn("[REDACTED]", output)
            self.assertEqual(
                build_dovecot_argv("/usr/local/sbin/dovecot", "/tmp/dovecot.conf"),
                ["/usr/local/sbin/dovecot", "-F", "-c", "/tmp/dovecot.conf"],
            )
            self.assertEqual(scrub_secret("pw=abc123", "abc123"), "pw=[REDACTED]")

    def test_verify_rejects_disabled_tls_and_write_methods(self) -> None:
        cfg_json = json.dumps(base_pop3_config(tls_enabled=False, allow_mailbox_write=False))
        for method in ("TLS", "WRITE_ROUNDTRIP"):
            buf = io.StringIO()
            with mock.patch.object(sys, "stdout", buf):
                rc = mail_verify.main(
                    [
                        "--profile",
                        "pop3",
                        "--host",
                        "127.0.0.1",
                        "--port",
                        "11110",
                        "--method",
                        method,
                        "--path",
                        "pop3",
                        "--config-json",
                        cfg_json,
                    ]
                )
            self.assertEqual(rc, 1)
            report = json.loads(buf.getvalue())
            self.assertFalse(report["passed"])
            self.assertNotIn("labpass-secret", buf.getvalue())

    def test_write_roundtrip_aborts_without_quit_if_failure_between_dele_and_rset(self) -> None:
        class _FakePop3:
            def __init__(self, _host: str, _port: int, timeout: float = 5.0) -> None:
                self.sock = object()
                self.stat_calls = 0
                self.quit_called = False
                self.close_called = False

            def user(self, _u: str) -> bytes:
                return b"+OK"

            def pass_(self, _p: str) -> bytes:
                return b"+OK"

            def stat(self) -> tuple[int, int]:
                self.stat_calls += 1
                if self.stat_calls == 1:
                    return (2, 744)
                raise RuntimeError("simulated mid-transaction failure after DELE")

            def dele(self, _which: int) -> bytes:
                return b"+OK Marked to be deleted."

            def rset(self) -> bytes:
                return b"+OK"

            def quit(self) -> bytes:
                self.quit_called = True
                return b"+OK Logging out."

            def close(self) -> None:
                self.close_called = True

        instances: list[_FakePop3] = []

        def _factory(host: str, port: int, timeout: float = 5.0) -> _FakePop3:
            inst = _FakePop3(host, port, timeout=timeout)
            instances.append(inst)
            return inst

        import time

        with mock.patch.object(mail_verify.poplib, "POP3", side_effect=_factory):
            result = mail_verify.pop3_check_write_roundtrip(
                "127.0.0.1",
                11110,
                base_pop3_config(allow_mailbox_write=True),
                time.monotonic() + 10.0,
            )

        self.assertFalse(result["passed"])
        self.assertEqual(len(instances), 1)
        self.assertTrue(instances[0].close_called)
        self.assertFalse(instances[0].quit_called)


if __name__ == "__main__":
    unittest.main()
