#!/usr/bin/env python3
"""Independent bounded SMTP/ESMTP/STARTTLS/AUTH verification client using stdlib smtplib."""
from __future__ import annotations

import argparse
import base64
import json
import signal
import smtplib
import ssl
import sys
import time
from typing import Any

from smtp_config import tls_file, validate_config

METHODS = ("EHLO", "MAIL_FLOW", "STARTTLS", "AUTH", "LIMITS", "ALL")
SESSION_PATH = "smtp"
SOCKET_TIMEOUT = 4.0
DEADLINE_SECONDS = 30.0
TLS_SERVER_NAME = "protocol-target-lab.test"


class Parser(argparse.ArgumentParser):
    def error(self, message: str) -> None:
        raise ValueError(message)


def remaining(deadline: float) -> float:
    left = deadline - time.monotonic()
    if left <= 0:
        raise TimeoutError("overall SMTP client deadline exceeded (30 seconds)")
    return min(SOCKET_TIMEOUT, left)


def make_client_tls_context() -> ssl.SSLContext:
    ctx = ssl.create_default_context(cafile=str(tls_file("lab.crt")))
    ctx.minimum_version = ssl.TLSVersion.TLSv1_2
    return ctx


def connect_smtp(host: str, port: int, deadline: float) -> tuple[smtplib.SMTP, int, str]:
    client = smtplib.SMTP(timeout=remaining(deadline))
    code, raw_banner = client.connect(host, port)
    banner = raw_banner.decode("utf-8", errors="replace")
    return client, code, banner


def close_quietly(client: smtplib.SMTP) -> None:
    try:
        client.quit()
    except Exception:
        try:
            client.close()
        except Exception:
            pass


def auth_plain(client: smtplib.SMTP, username: str, password: str) -> tuple[int, str]:
    token = base64.b64encode(f"\x00{username}\x00{password}".encode("utf-8")).decode("ascii")
    code, msg = client.docmd("AUTH", f"PLAIN {token}")
    return code, msg.decode("utf-8", errors="replace")


def auth_login(client: smtplib.SMTP, username: str, password: str) -> tuple[int, str]:
    code, msg = client.docmd("AUTH", "LOGIN")
    if code != 334:
        return code, msg.decode("utf-8", errors="replace")
    user_b64 = base64.b64encode(username.encode("utf-8")).decode("ascii")
    code, msg = client.docmd(user_b64)
    if code != 334:
        return code, msg.decode("utf-8", errors="replace")
    pass_b64 = base64.b64encode(password.encode("utf-8")).decode("ascii")
    code, msg = client.docmd(pass_b64)
    return code, msg.decode("utf-8", errors="replace")


def run_check(
    name: str,
    request_summary: dict[str, object],
    fn,
) -> dict[str, object]:
    started = time.monotonic()
    result: dict[str, object] = {
        "name": name,
        "passed": False,
        "request": request_summary,
        "response": {},
    }
    try:
        result["response"] = fn()
        result["passed"] = True
    except Exception as exc:
        result["error"] = str(exc)[:512]
    result["seconds"] = round(time.monotonic() - started, 6)
    return result


def check_ehlo(
    host: str, port: int, config: dict[str, object], deadline: float
) -> dict[str, object]:
    hostname = str(config["hostname"])
    starttls_enabled = bool(config["starttls_enabled"])
    auth_mode = str(config["auth_mode"])
    max_message_bytes = int(config["max_message_bytes"])  # type: ignore[arg-type]

    def _run() -> dict[str, object]:
        client, banner_code, banner = connect_smtp(host, port, deadline)
        try:
            if banner_code != 220:
                raise ValueError(f"expected 220 SMTP banner, got {banner_code}: {banner}")
            if hostname not in banner:
                raise ValueError(f"SMTP banner missing configured hostname {hostname!r}: {banner}")
            ehlo_code, ehlo_raw = client.ehlo("verifier.protocol-target-lab.test")
            ehlo_text = ehlo_raw.decode("utf-8", errors="replace")
            if ehlo_code != 250:
                raise ValueError(f"EHLO returned {ehlo_code}: {ehlo_text}")
            if hostname not in ehlo_text:
                raise ValueError(f"EHLO response missing hostname {hostname!r}: {ehlo_text}")
            features = dict(client.esmtp_features)
            size_val = features.get("size")
            if size_val != str(max_message_bytes):
                raise ValueError(
                    f"EHLO SIZE={size_val!r} did not match max_message_bytes={max_message_bytes}"
                )
            has_starttls = "starttls" in features
            if has_starttls != starttls_enabled:
                raise ValueError(
                    f"EHLO STARTTLS advertisement={has_starttls} != starttls_enabled={starttls_enabled}"
                )
            has_auth = "auth" in features
            expect_auth = auth_mode != "none"
            if has_auth != expect_auth:
                raise ValueError(
                    f"EHLO AUTH advertisement={has_auth} != expected {expect_auth} (auth_mode={auth_mode})"
                )
            if expect_auth:
                mechs = set(features["auth"].upper().split())
                if not {"PLAIN", "LOGIN"}.issubset(mechs):
                    raise ValueError(f"EHLO AUTH missing PLAIN/LOGIN mechanisms: {features['auth']!r}")
            noop_code, _ = client.noop()
            if noop_code != 250:
                raise ValueError(f"NOOP returned {noop_code}")
            quit_code, _ = client.quit()
            if quit_code != 221:
                raise ValueError(f"QUIT returned {quit_code}")
            return {
                "banner_code": banner_code,
                "banner": banner[:256],
                "ehlo_code": ehlo_code,
                "esmtp_features": features,
                "quit_code": quit_code,
            }
        finally:
            try:
                client.close()
            except Exception:
                pass

    return run_check(
        "EHLO/banner-and-capabilities",
        {"command": "EHLO", "host": host, "port": port, "expected_hostname": hostname},
        _run,
    )


def check_starttls(
    host: str, port: int, config: dict[str, object], deadline: float
) -> dict[str, object]:
    hostname = str(config["hostname"])

    def _run() -> dict[str, object]:
        client, banner_code, _ = connect_smtp(host, port, deadline)
        try:
            if banner_code != 220:
                raise ValueError(f"expected 220 banner, got {banner_code}")
            code, _ = client.ehlo("tls-verifier.protocol-target-lab.test")
            if code != 250 or not client.has_extn("starttls"):
                raise ValueError("STARTTLS not advertised before TLS upgrade")
            # smtplib passes self._host as server_hostname to SSLContext.wrap_socket;
            # set it to the lab certificate's CN/SAN so strict hostname verification runs.
            client._host = TLS_SERVER_NAME
            tls_code, tls_msg = client.starttls(context=make_client_tls_context())
            if tls_code != 220:
                raise ValueError(f"STARTTLS returned {tls_code}: {tls_msg!r}")
            sock = client.sock
            if not isinstance(sock, ssl.SSLSocket):
                raise ValueError("socket was not upgraded to SSLSocket")
            tls_version = sock.version()
            cipher = sock.cipher()
            post_code, post_raw = client.ehlo("tls-verifier.protocol-target-lab.test")
            if post_code != 250:
                raise ValueError(f"post-STARTTLS EHLO returned {post_code}")
            if client.has_extn("starttls"):
                raise ValueError("STARTTLS must not be re-advertised after TLS upgrade")
            if hostname not in post_raw.decode("utf-8", errors="replace"):
                raise ValueError("post-STARTTLS EHLO missing configured hostname")
            noop_code, _ = client.noop()
            if noop_code != 250:
                raise ValueError(f"post-STARTTLS NOOP returned {noop_code}")
            quit_code, _ = client.quit()
            return {
                "starttls_code": tls_code,
                "tls_version": tls_version,
                "cipher": cipher[0] if cipher else None,
                "verified_server_name": TLS_SERVER_NAME,
                "post_tls_features": dict(client.esmtp_features),
                "quit_code": quit_code,
            }
        finally:
            try:
                client.close()
            except Exception:
                pass

    return run_check(
        "STARTTLS/handshake-and-post-ehlo",
        {
            "command": "STARTTLS",
            "host": host,
            "port": port,
            "server_name": TLS_SERVER_NAME,
        },
        _run,
    )


def check_auth(
    host: str, port: int, config: dict[str, object], deadline: float
) -> list[dict[str, object]]:
    auth_mode = str(config["auth_mode"])
    username = str(config["username"])
    password = str(config["password"])
    starttls_enabled = bool(config["starttls_enabled"])
    checks: list[dict[str, object]] = []

    def _open_ready() -> smtplib.SMTP:
        client, code, _ = connect_smtp(host, port, deadline)
        try:
            if code != 220:
                raise ValueError(f"expected 220 banner, got {code}")
            client.ehlo("auth-verifier.protocol-target-lab.test")
            if starttls_enabled and client.has_extn("starttls"):
                client._host = TLS_SERVER_NAME
                client.starttls(context=make_client_tls_context())
                client.ehlo("auth-verifier.protocol-target-lab.test")
            return client
        except Exception:
            client.close()
            raise

    def _bad_creds() -> dict[str, object]:
        client = _open_ready()
        try:
            wrong_pw = password + "-wrong" if len(password) < 58 else "wrong-password-check"
            if wrong_pw == password:
                wrong_pw = "different-wrong-password"
            code, msg = auth_plain(client, username, wrong_pw)
            if code != 535:
                raise ValueError(f"expected 535 for invalid credentials, got {code}: {msg}")
            return {"code": code, "reply": msg[:128], "rejected": True}
        finally:
            close_quietly(client)

    def _valid_plain() -> dict[str, object]:
        client = _open_ready()
        try:
            code, msg = auth_plain(client, username, password)
            if code != 235:
                raise ValueError(f"AUTH PLAIN expected 235, got {code}: {msg}")
            return {"mechanism": "PLAIN", "code": code, "reply": msg[:128], "authenticated": True}
        finally:
            close_quietly(client)

    def _valid_login() -> dict[str, object]:
        client = _open_ready()
        try:
            code, msg = auth_login(client, username, password)
            if code != 235:
                raise ValueError(f"AUTH LOGIN expected 235, got {code}: {msg}")
            return {"mechanism": "LOGIN", "code": code, "reply": msg[:128], "authenticated": True}
        finally:
            close_quietly(client)

    checks.append(
        run_check(
            "AUTH/invalid-credentials-rejected",
            {"mechanism": "PLAIN", "username": username, "password": "[REDACTED]", "expect": 535},
            _bad_creds,
        )
    )
    checks.append(
        run_check(
            "AUTH/plain-valid",
            {"mechanism": "PLAIN", "username": username, "password": "[REDACTED]", "expect": 235},
            _valid_plain,
        )
    )
    checks.append(
        run_check(
            "AUTH/login-valid",
            {"mechanism": "LOGIN", "username": username, "password": "[REDACTED]", "expect": 235},
            _valid_login,
        )
    )

    if auth_mode == "required":
        def _unauth_rejected() -> dict[str, object]:
            client = _open_ready()
            try:
                code, msg = client.mail("unauth@protocol-target-lab.test")
                reply = msg.decode("utf-8", errors="replace")
                if code != 530:
                    raise ValueError(
                        f"auth_mode=required expected 530 before MAIL FROM, got {code}: {reply}"
                    )
                return {"code": code, "reply": reply[:128], "blocked_without_auth": True}
            finally:
                close_quietly(client)

        checks.append(
            run_check(
                "AUTH/unauthenticated-mail-rejected",
                {"command": "MAIL FROM (unauthenticated)", "auth_mode": "required", "expect": 530},
                _unauth_rejected,
            )
        )

    return checks


def check_mail_flow(
    host: str, port: int, config: dict[str, object], deadline: float
) -> dict[str, object]:
    auth_mode = str(config["auth_mode"])
    response_mode = str(config["response_mode"])
    username = str(config["username"])
    password = str(config["password"])
    sender = "sender@protocol-target-lab.test"
    recipient = "recipient@protocol-target-lab.test"
    message = (
        f"From: {sender}\r\n"
        f"To: {recipient}\r\n"
        "Subject: Protocol Target Lab SMTP Verification\r\n"
        "\r\n"
        "Deterministic SMTP verification payload.\r\n"
    ).encode("utf-8")

    def _run() -> dict[str, object]:
        client, banner_code, _ = connect_smtp(host, port, deadline)
        try:
            if banner_code != 220:
                raise ValueError(f"expected 220 banner, got {banner_code}")
            ehlo_code, _ = client.ehlo("mailflow.protocol-target-lab.test")
            if ehlo_code != 250:
                raise ValueError(f"EHLO returned {ehlo_code}")
            authenticated = False
            if auth_mode == "required":
                code, msg = auth_plain(client, username, password)
                if code != 235:
                    raise ValueError(f"required AUTH PLAIN failed: {code} {msg}")
                authenticated = True

            mail_code, mail_msg = client.mail(sender)
            if mail_code != 250:
                raise ValueError(
                    f"MAIL FROM returned {mail_code}: {mail_msg.decode('utf-8', errors='replace')}"
                )
            rcpt_code, rcpt_msg = client.rcpt(recipient)
            rcpt_reply = rcpt_msg.decode("utf-8", errors="replace")
            if response_mode == "reject_rcpt":
                if rcpt_code != 550:
                    raise ValueError(
                        f"response_mode=reject_rcpt expected 550 on RCPT TO, got {rcpt_code}: {rcpt_reply}"
                    )
                return {
                    "response_mode": response_mode,
                    "authenticated": authenticated,
                    "mail_code": mail_code,
                    "rcpt_code": rcpt_code,
                    "rcpt_reply": rcpt_reply[:128],
                }
            if rcpt_code != 250:
                raise ValueError(f"RCPT TO returned {rcpt_code}: {rcpt_reply}")

            data_code, data_msg = client.data(message)
            data_reply = data_msg.decode("utf-8", errors="replace")
            if response_mode == "tempfail_data":
                if data_code != 451:
                    raise ValueError(
                        f"response_mode=tempfail_data expected 451 on DATA, got {data_code}: {data_reply}"
                    )
                return {
                    "response_mode": response_mode,
                    "authenticated": authenticated,
                    "mail_code": mail_code,
                    "rcpt_code": rcpt_code,
                    "data_code": data_code,
                    "data_reply": data_reply[:128],
                    "message_bytes": len(message),
                }
            if data_code != 250:
                raise ValueError(f"DATA returned {data_code}: {data_reply}")
            return {
                "response_mode": response_mode,
                "authenticated": authenticated,
                "mail_code": mail_code,
                "rcpt_code": rcpt_code,
                "data_code": data_code,
                "data_reply": data_reply[:128],
                "message_bytes": len(message),
            }
        finally:
            close_quietly(client)

    return run_check(
        f"MAIL_FLOW/{response_mode}",
        {
            "mail_from": sender,
            "rcpt_to": recipient,
            "response_mode": response_mode,
            "auth_mode": auth_mode,
            "message_bytes": len(message),
        },
        _run,
    )


def check_limits(
    host: str, port: int, config: dict[str, object], deadline: float
) -> list[dict[str, object]]:
    max_bytes = int(config["max_message_bytes"])  # type: ignore[arg-type]
    auth_mode = str(config["auth_mode"])
    response_mode = str(config["response_mode"])
    username = str(config["username"])
    password = str(config["password"])
    checks: list[dict[str, object]] = []

    def _prepare_session() -> smtplib.SMTP:
        client, banner_code, _ = connect_smtp(host, port, deadline)
        try:
            if banner_code != 220:
                raise ValueError(f"expected 220 banner, got {banner_code}")
            client.ehlo("limits.protocol-target-lab.test")
            if auth_mode == "required":
                code, msg = auth_plain(client, username, password)
                if code != 235:
                    raise ValueError(f"required AUTH PLAIN failed: {code} {msg}")
            return client
        except Exception:
            client.close()
            raise

    declared_oversize = max_bytes + 1024

    def _size_param_reject() -> dict[str, object]:
        client = _prepare_session()
        try:
            code, msg = client.mail(
                "limits@protocol-target-lab.test",
                options=[f"SIZE={declared_oversize}"],
            )
            reply = msg.decode("utf-8", errors="replace")
            if code != 552:
                raise ValueError(
                    f"MAIL FROM SIZE={declared_oversize} expected 552, got {code}: {reply}"
                )
            return {
                "code": code,
                "reply": reply[:128],
                "declared_size": declared_oversize,
                "limit": max_bytes,
            }
        finally:
            close_quietly(client)

    checks.append(
        run_check(
            "LIMITS/mail-size-parameter-rejected",
            {"command": f"MAIL FROM SIZE={declared_oversize}", "max_message_bytes": max_bytes},
            _size_param_reject,
        )
    )

    if response_mode != "reject_rcpt":
        def _oversize_data_reject() -> dict[str, object]:
            client = _prepare_session()
            try:
                mail_code, _ = client.mail("limits@protocol-target-lab.test")
                if mail_code != 250:
                    raise ValueError(f"MAIL FROM returned {mail_code}")
                rcpt_code, _ = client.rcpt("recipient@protocol-target-lab.test")
                if rcpt_code != 250:
                    raise ValueError(f"RCPT TO returned {rcpt_code}")
                # Build RFC-compliant 80-byte lines so we trigger SIZE (552), not line-length (500).
                line = (b"A" * 78) + b"\r\n"
                repeats = (max_bytes // len(line)) + 16
                payload = b"Subject: Oversize\r\n\r\n" + (line * repeats)
                code, msg = client.data(payload)
                reply = msg.decode("utf-8", errors="replace")
                if code != 552:
                    raise ValueError(
                        f"oversized DATA ({len(payload)} bytes > {max_bytes}) expected 552, got {code}: {reply}"
                    )
                return {
                    "code": code,
                    "reply": reply[:128],
                    "sent_bytes": len(payload),
                    "limit": max_bytes,
                }
            finally:
                close_quietly(client)

        checks.append(
            run_check(
                "LIMITS/oversize-data-rejected",
                {"command": "DATA (> max_message_bytes)", "max_message_bytes": max_bytes},
                _oversize_data_reject,
            )
        )

    return checks


def main() -> int:
    started = time.monotonic()
    deadline = started + DEADLINE_SECONDS
    report: dict[str, object] = {"passed": False, "checks": []}

    def _timeout(_signum: int, _frame: object) -> None:
        raise TimeoutError("overall SMTP client deadline exceeded (30 seconds)")

    signal.signal(signal.SIGALRM, _timeout)
    signal.alarm(int(DEADLINE_SECONDS))
    try:
        parser = Parser(description=__doc__)
        parser.add_argument("--host", required=True)
        parser.add_argument("--port", type=int, required=True)
        parser.add_argument("--method", choices=METHODS, default="ALL")
        parser.add_argument("--path", default=SESSION_PATH)
        parser.add_argument("--config-json", required=True)
        parser.add_argument("--health", action="store_true")
        args = parser.parse_args()
        config = validate_config(json.loads(args.config_json))
        if not (1 <= args.port <= 65535):
            raise ValueError("port must be between 1 and 65535")
        if args.path != SESSION_PATH:
            raise ValueError(f"path must be {SESSION_PATH!r}")

        checks: list[dict[str, object]] = []
        starttls_enabled = bool(config["starttls_enabled"])
        auth_mode = str(config["auth_mode"])

        if args.health:
            checks.append(check_ehlo(args.host, args.port, config, deadline))
            if starttls_enabled:
                checks.append(check_starttls(args.host, args.port, config, deadline))
        else:
            method = args.method
            if method == "STARTTLS" and not starttls_enabled:
                raise ValueError("STARTTLS case requires starttls_enabled=true")
            if method == "AUTH" and auth_mode == "none":
                raise ValueError("AUTH case requires auth_mode=optional or required")

            if method in ("EHLO", "ALL"):
                checks.append(check_ehlo(args.host, args.port, config, deadline))
            if method == "STARTTLS" or (method == "ALL" and starttls_enabled):
                checks.append(check_starttls(args.host, args.port, config, deadline))
            if method == "AUTH" or (method == "ALL" and auth_mode != "none"):
                checks.extend(check_auth(args.host, args.port, config, deadline))
            if method in ("MAIL_FLOW", "ALL"):
                checks.append(check_mail_flow(args.host, args.port, config, deadline))
            if method in ("LIMITS", "ALL"):
                checks.extend(check_limits(args.host, args.port, config, deadline))

        report["checks"] = checks
    except Exception as exc:
        report["error"] = str(exc)[:512]
    finally:
        signal.alarm(0)

    checks_list: list[Any] = report["checks"]  # type: ignore[assignment]
    passed_count = sum(1 for c in checks_list if c.get("passed"))
    report["summary"] = {
        "total": len(checks_list),
        "passed": passed_count,
        "failed": len(checks_list) - passed_count,
    }
    report["passed"] = (
        bool(checks_list) and passed_count == len(checks_list) and "error" not in report
    )
    report["seconds"] = round(time.monotonic() - started, 6)
    raw = json.dumps(report, separators=(",", ":"), allow_nan=False)
    if len(raw.encode("utf-8")) > 524288:
        report = {
            "passed": False,
            "checks": [],
            "summary": report["summary"],
            "seconds": report["seconds"],
            "error": "client report exceeds 512 KiB",
        }
        raw = json.dumps(report, separators=(",", ":"))
    print(raw, flush=True)
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
