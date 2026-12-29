#!/usr/bin/env python3
"""Independent bounded RFC 959 FTP verification client using Python stdlib ftplib."""
from __future__ import annotations

import argparse
import ftplib
import hashlib
import io
import json
import re
import signal
import socket
import sys
import time
import uuid

from ftp_config import (
    FIXTURE_PUB_DIR,
    FIXTURE_PUB_HELLO_BYTES,
    FIXTURE_PUB_HELLO_PATH,
    FIXTURE_README_BYTES,
    FIXTURE_README_PATH,
    FIXTURE_SAMPLE_BYTES,
    FIXTURE_SAMPLE_PATH,
    validate_config,
)

METHODS = ("BANNER_LOGIN", "LIST_RETR", "PASV_DATA", "AUTH_REJECT", "WRITE_ROUNDTRIP", "ALL")
SESSION_PATH = "ftp"
SOCKET_TIMEOUT = 4.0
DEADLINE_SECONDS = 30.0
PASV_RE = re.compile(r"\((\d+),(\d+),(\d+),(\d+),(\d+),(\d+)\)")


class Parser(argparse.ArgumentParser):
    def error(self, message: str) -> None:
        raise ValueError(message)


def remaining(deadline: float) -> float:
    left = deadline - time.monotonic()
    if left <= 0:
        raise TimeoutError("overall FTP client deadline exceeded (30 seconds)")
    return min(SOCKET_TIMEOUT, left)


def connect_ftp(host: str, port: int, deadline: float) -> tuple[ftplib.FTP, str]:
    client = ftplib.FTP(timeout=remaining(deadline))
    # Never blindly connect to a masqueraded external IP when verifying locally.
    client.trust_server_pasv_ipv4_address = False
    welcome = client.connect(host, port, timeout=remaining(deadline))
    return client, welcome


def _drain_peer_fin(client: ftplib.FTP, timeout: float = 0.5) -> None:
    """Wait briefly for the server's TCP FIN after QUIT so single-slot servers release ip_map."""
    sock = getattr(client, "sock", None)
    if sock is None:
        return
    try:
        sock.settimeout(timeout)
        while sock.recv(256):
            pass
    except OSError:
        pass


def quit_cleanly(client: ftplib.FTP) -> str:
    """Send QUIT, wait for peer FIN before closing the local socket, and return the 221 reply."""
    resp = client.voidcmd("QUIT")
    _drain_peer_fin(client)
    client.close()
    return resp


def close_quietly(client: ftplib.FTP) -> None:
    try:
        quit_cleanly(client)
    except Exception:
        try:
            client.close()
        except Exception:
            pass


def parse_pasv_reply(reply: str) -> tuple[str, int]:
    match = PASV_RE.search(reply)
    if not match:
        raise ValueError(f"could not parse RFC 959 PASV tuple from reply: {reply!r}")
    parts = [int(group) for group in match.groups()]
    if any(not (0 <= val <= 255) for val in parts):
        raise ValueError(f"out-of-range octet in PASV reply: {reply!r}")
    ip = f"{parts[0]}.{parts[1]}.{parts[2]}.{parts[3]}"
    port = parts[4] * 256 + parts[5]
    return ip, port


def run_check(name: str, request_summary: dict[str, object], fn) -> dict[str, object]:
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


def check_banner_login(
    host: str, port: int, config: dict[str, object], deadline: float
) -> dict[str, object]:
    banner = str(config["banner"])
    username = str(config["username"])
    password = str(config["password"])
    anonymous_enabled = bool(config["anonymous_enabled"])

    def _run() -> dict[str, object]:
        client, welcome = connect_ftp(host, port, deadline)
        try:
            if not welcome.startswith("220"):
                raise ValueError(f"expected 220 FTP banner, got: {welcome!r}")
            if banner not in welcome:
                raise ValueError(f"FTP banner missing configured text {banner!r}: {welcome!r}")
            login_resp = client.login(username, password)
            if not login_resp.startswith("230"):
                raise ValueError(f"authenticated login failed: {login_resp!r}")
            syst_resp = client.sendcmd("SYST")
            pwd_resp = client.pwd()
            noop_resp = client.voidcmd("NOOP")
            quit_resp = quit_cleanly(client)
        except Exception:
            close_quietly(client)
            raise

        summary: dict[str, object] = {
            "welcome": welcome[:160],
            "login": login_resp[:120],
            "syst": syst_resp[:120],
            "pwd": pwd_resp,
            "noop": noop_resp[:120],
            "quit": quit_resp[:120],
        }

        if anonymous_enabled:
            anon_client, _ = connect_ftp(host, port, deadline)
            try:
                anon_login = anon_client.login("anonymous", "verifier@protocol-target-lab.test")
                if not anon_login.startswith("230"):
                    raise ValueError(f"anonymous login failed: {anon_login!r}")
                anon_pwd = anon_client.pwd()
                anon_quit = quit_cleanly(anon_client)
                summary["anonymous_login"] = anon_login[:120]
                summary["anonymous_pwd"] = anon_pwd
                summary["anonymous_quit"] = anon_quit[:120]
            except Exception:
                close_quietly(anon_client)
                raise

        return summary

    return run_check(
        "BANNER_LOGIN",
        {
            "host": host,
            "port": port,
            "username": username,
            "anonymous_enabled": anonymous_enabled,
            "commands": ["220", "USER", "PASS [REDACTED]", "SYST", "PWD", "NOOP", "QUIT"],
        },
        _run,
    )


def check_list_retr(
    host: str, port: int, config: dict[str, object], deadline: float
) -> dict[str, object]:
    username = str(config["username"])
    password = str(config["password"])

    def _run() -> dict[str, object]:
        client, _ = connect_ftp(host, port, deadline)
        try:
            client.login(username, password)
            nlst = sorted(client.nlst())
            for expected_name in (FIXTURE_README_PATH, FIXTURE_SAMPLE_PATH, FIXTURE_PUB_DIR):
                if expected_name not in nlst:
                    raise ValueError(f"NLST missing expected fixture {expected_name!r}: {nlst}")

            list_lines: list[str] = []
            client.retrlines("LIST", list_lines.append)
            if len(list_lines) < 3:
                raise ValueError(f"LIST returned fewer entries than expected: {list_lines}")

            readme_buf = io.BytesIO()
            client.retrbinary(f"RETR {FIXTURE_README_PATH}", readme_buf.write)
            if readme_buf.getvalue() != FIXTURE_README_BYTES:
                raise ValueError("RETR README.txt content did not match deterministic fixture")

            pub_buf = io.BytesIO()
            client.retrbinary(f"RETR {FIXTURE_PUB_HELLO_PATH}", pub_buf.write)
            if pub_buf.getvalue() != FIXTURE_PUB_HELLO_BYTES:
                raise ValueError("RETR pub/hello.txt content did not match deterministic fixture")

            sample_buf = io.BytesIO()
            client.retrbinary(f"RETR {FIXTURE_SAMPLE_PATH}", sample_buf.write)
            if sample_buf.getvalue() != FIXTURE_SAMPLE_BYTES:
                raise ValueError("RETR sample.bin bytes did not match deterministic fixture")

            quit_cleanly(client)
            return {
                "nlst": nlst,
                "list_count": len(list_lines),
                "readme_bytes": len(readme_buf.getvalue()),
                "pub_hello_bytes": len(pub_buf.getvalue()),
                "sample_bytes": len(sample_buf.getvalue()),
                "sample_sha256": hashlib.sha256(sample_buf.getvalue()).hexdigest(),
            }
        except Exception:
            close_quietly(client)
            raise

    return run_check(
        "LIST_RETR",
        {
            "host": host,
            "port": port,
            "commands": ["NLST", "LIST", f"RETR {FIXTURE_README_PATH}", f"RETR {FIXTURE_PUB_HELLO_PATH}", f"RETR {FIXTURE_SAMPLE_PATH}"],
        },
        _run,
    )


def check_pasv_data(
    host: str, port: int, config: dict[str, object], deadline: float
) -> dict[str, object]:
    username = str(config["username"])
    password = str(config["password"])
    pasv_start = int(config["passive_port_start"])  # type: ignore[arg-type]
    pasv_end = int(config["passive_port_end"])  # type: ignore[arg-type]
    masquerade = str(config["masquerade_address"])

    def _run() -> dict[str, object]:
        client, _ = connect_ftp(host, port, deadline)
        try:
            client.login(username, password)
            client.voidcmd("TYPE I")
            pasv_reply = client.sendcmd("PASV")
            if not pasv_reply.startswith("227"):
                raise ValueError(f"expected 227 PASV reply, got: {pasv_reply!r}")
            pasv_ip, pasv_port = parse_pasv_reply(pasv_reply)
            if not (pasv_start <= pasv_port <= pasv_end):
                raise ValueError(
                    f"PASV port {pasv_port} outside configured range [{pasv_start}, {pasv_end}]"
                )
            if masquerade and pasv_ip != masquerade:
                raise ValueError(
                    f"PASV advertised IP {pasv_ip} did not match masquerade_address {masquerade}"
                )

            # Open the passive data socket directly to the control host (works locally even with masquerade_address).
            chunks: list[bytes] = []
            with socket.create_connection((host, pasv_port), timeout=remaining(deadline)) as data_sock:
                retr_start = client.sendcmd(f"RETR {FIXTURE_README_PATH}")
                if not retr_start.startswith(("125", "150")):
                    raise ValueError(f"unexpected RETR preliminary reply: {retr_start!r}")
                while True:
                    chunk = data_sock.recv(4096)
                    if not chunk:
                        break
                    chunks.append(chunk)
            transfer_done = client.voidresp()
            payload = b"".join(chunks)
            if payload != FIXTURE_README_BYTES:
                raise ValueError("PASV data transfer bytes did not match README.txt fixture")
            quit_cleanly(client)
            return {
                "pasv_reply": pasv_reply[:160],
                "advertised_ip": pasv_ip,
                "passive_port": pasv_port,
                "passive_range": [pasv_start, pasv_end],
                "masquerade_address": masquerade or None,
                "transfer_bytes": len(payload),
                "completion": transfer_done[:120],
            }
        except Exception:
            close_quietly(client)
            raise

    return run_check(
        "PASV_DATA",
        {
            "host": host,
            "port": port,
            "expected_passive_range": [pasv_start, pasv_end],
            "masquerade_address": masquerade or None,
            "commands": ["TYPE I", "PASV", f"RETR {FIXTURE_README_PATH}"],
        },
        _run,
    )


def check_auth_reject(
    host: str, port: int, config: dict[str, object], deadline: float
) -> dict[str, object]:
    username = str(config["username"])
    password = str(config["password"])
    anonymous_enabled = bool(config["anonymous_enabled"])
    allow_write = bool(config["allow_write"])

    def _run() -> dict[str, object]:
        summary: dict[str, object] = {}

        # 1. Bad password must be rejected with 530.
        bad_client, _ = connect_ftp(host, port, deadline)
        try:
            wrong_pw = password + "-wrong"
            try:
                bad_client.login(username, wrong_pw)
            except ftplib.error_perm as exc:
                reply = str(exc)
                if not reply.startswith("530"):
                    raise ValueError(f"expected 530 on bad password, got: {reply!r}") from exc
                summary["bad_password_reply"] = reply[:120]
            else:
                raise ValueError("bad password was unexpectedly accepted")
        finally:
            close_quietly(bad_client)

        # 2. Anonymous login rejected with 530 when anonymous_enabled is false.
        if not anonymous_enabled:
            anon_client, _ = connect_ftp(host, port, deadline)
            try:
                try:
                    anon_client.login("anonymous", "verifier@protocol-target-lab.test")
                except ftplib.error_perm as exc:
                    reply = str(exc)
                    if not reply.startswith("530"):
                        raise ValueError(f"expected 530 on disabled anonymous login, got: {reply!r}") from exc
                    summary["anonymous_rejected_reply"] = reply[:120]
                else:
                    raise ValueError("anonymous login was unexpectedly accepted while anonymous_enabled=false")
            finally:
                close_quietly(anon_client)

        # 3. Write rejected with 550 when allow_write is false.
        if not allow_write:
            ro_client, _ = connect_ftp(host, port, deadline)
            try:
                ro_client.login(username, password)
                try:
                    ro_client.storbinary("STOR plab-ro-check.txt", io.BytesIO(b"denied"))
                except ftplib.error_perm as exc:
                    reply = str(exc)
                    if not reply.startswith("550"):
                        raise ValueError(f"expected 550 on read-only STOR, got: {reply!r}") from exc
                    summary["readonly_stor_reply"] = reply[:120]
                else:
                    raise ValueError("STOR was unexpectedly accepted while allow_write=false")
            finally:
                close_quietly(ro_client)

        return summary

    return run_check(
        "AUTH_REJECT",
        {
            "host": host,
            "port": port,
            "anonymous_enabled": anonymous_enabled,
            "allow_write": allow_write,
            "checks": [
                "bad_password_530",
                *([] if anonymous_enabled else ["anonymous_disabled_530"]),
                *([] if allow_write else ["readonly_stor_550"]),
            ],
        },
        _run,
    )


def check_write_roundtrip(
    host: str, port: int, config: dict[str, object], deadline: float
) -> dict[str, object]:
    username = str(config["username"])
    password = str(config["password"])
    max_file_bytes = int(config["max_file_bytes"])  # type: ignore[arg-type]

    def _run() -> dict[str, object]:
        nonce = uuid.uuid4().hex[:10]
        test_name = f"plab-verify-{nonce}.bin"
        oversized_name = f"plab-oversized-{nonce}.bin"
        payload = (f"plab-ftp-roundtrip-{nonce}\n".encode("ascii") * 4)[:256]
        oversized_len = max_file_bytes + 1024
        oversized_payload = b"X" * oversized_len

        client, _ = connect_ftp(host, port, deadline)
        try:
            client.login(username, password)
            stor_resp = client.storbinary(f"STOR {test_name}", io.BytesIO(payload))
            if not stor_resp.startswith("226"):
                raise ValueError(f"unexpected STOR completion reply: {stor_resp!r}")

            fetched = io.BytesIO()
            client.retrbinary(f"RETR {test_name}", fetched.write)
            if fetched.getvalue() != payload:
                raise ValueError("RETR after STOR returned mismatched bytes")

            dele_resp = client.delete(test_name)
            if not dele_resp.startswith("250"):
                raise ValueError(f"unexpected DELE reply: {dele_resp!r}")

            # Confirm deletion.
            try:
                client.retrbinary(f"RETR {test_name}", lambda _: None)
            except ftplib.error_perm as exc:
                if not str(exc).startswith("550"):
                    raise ValueError(f"expected 550 after DELE, got: {exc!r}") from exc
            else:
                raise ValueError("deleted file was still retrievable")

            # Verify oversized upload > max_file_bytes is rejected with 552 and cleaned up.
            oversized_reply = ""
            try:
                client.storbinary(f"STOR {oversized_name}", io.BytesIO(oversized_payload), blocksize=8192)
            except ftplib.error_perm as exc:
                oversized_reply = str(exc)
                if not oversized_reply.startswith("552"):
                    raise ValueError(f"expected 552 on oversized STOR, got: {oversized_reply!r}") from exc
            except OSError as exc:
                # Server may close the data socket mid-stream while sending 552 on control channel.
                try:
                    oversized_reply = client.voidresp()
                except ftplib.error_perm as perm_exc:
                    oversized_reply = str(perm_exc)
                if not oversized_reply.startswith("552"):
                    raise ValueError(
                        f"expected 552 on oversized STOR after data abort ({exc}), got: {oversized_reply!r}"
                    ) from exc
            else:
                # Best-effort cleanup before failing.
                try:
                    client.delete(oversized_name)
                except Exception:
                    pass
                raise ValueError(
                    f"oversized upload ({oversized_len} bytes > max_file_bytes={max_file_bytes}) was accepted"
                )
        finally:
            # Always release the primary control slot before opening verify_client
            # so max_connections=1 succeeds without hitting 421.
            close_quietly(client)

        # Verify no partial oversized file remains (reconnect cleanly on a fresh slot).
        verify_client, _ = connect_ftp(host, port, deadline)
        try:
            verify_client.login(username, password)
            listing = verify_client.nlst()
            if oversized_name in listing:
                raise ValueError(f"partial oversized upload {oversized_name!r} was not cleaned up")
            quit_cleanly(verify_client)
        except Exception:
            close_quietly(verify_client)
            raise

        return {
            "filename": test_name,
            "stored_bytes": len(payload),
            "stor_reply": stor_resp[:120],
            "dele_reply": dele_resp[:120],
            "oversized_bytes": oversized_len,
            "oversized_rejected_reply": oversized_reply[:160],
            "partial_cleaned": True,
        }

    return run_check(
        "WRITE_ROUNDTRIP",
        {
            "host": host,
            "port": port,
            "max_file_bytes": max_file_bytes,
            "commands": ["STOR", "RETR", "DELE", "STOR (>max_file_bytes -> 552)"],
        },
        _run,
    )


def run_health(host: str, port: int, config: dict[str, object], deadline: float) -> dict[str, object]:
    """Fast readiness probe checking 220 banner + NOOP + QUIT without using credentials."""
    banner = str(config["banner"])
    started = time.monotonic()
    client, welcome = connect_ftp(host, port, deadline)
    try:
        if not welcome.startswith("220"):
            raise ValueError(f"expected 220 banner, got: {welcome!r}")
        if banner not in welcome:
            raise ValueError(f"FTP banner missing configured text {banner!r}")
        noop_resp = client.voidcmd("NOOP")
        if not noop_resp.startswith("200"):
            raise ValueError(f"expected 200 NOOP reply, got: {noop_resp!r}")
        quit_resp = quit_cleanly(client)
        return {
            "passed": True,
            "welcome": welcome[:160],
            "noop": noop_resp[:120],
            "quit": quit_resp[:120],
            "seconds": round(time.monotonic() - started, 6),
        }
    except Exception:
        close_quietly(client)
        raise


def execute(
    host: str,
    port: int,
    method: str,
    path: str,
    config: dict[str, object],
    *,
    health: bool = False,
) -> dict[str, object]:
    deadline = time.monotonic() + DEADLINE_SECONDS
    if health:
        return run_health(host, port, config, deadline)

    if path != SESSION_PATH:
        raise ValueError(f"unsupported FTP verification path: {path!r}")
    if method not in METHODS:
        raise ValueError(f"unsupported FTP verification method: {method!r}")
    if method == "WRITE_ROUNDTRIP" and not bool(config["allow_write"]):
        raise ValueError("WRITE_ROUNDTRIP requires allow_write=true")

    started = time.monotonic()
    selected = (
        ["BANNER_LOGIN", "LIST_RETR", "PASV_DATA", "AUTH_REJECT"]
        if method == "ALL"
        else [method]
    )
    dispatch = {
        "BANNER_LOGIN": check_banner_login,
        "LIST_RETR": check_list_retr,
        "PASV_DATA": check_pasv_data,
        "AUTH_REJECT": check_auth_reject,
        "WRITE_ROUNDTRIP": check_write_roundtrip,
    }
    checks = [dispatch[name](host, port, config, deadline) for name in selected]
    passed_count = sum(1 for item in checks if item["passed"])
    failed_count = len(checks) - passed_count
    return {
        "passed": failed_count == 0 and len(checks) > 0,
        "method": method,
        "path": path,
        "checks": checks,
        "summary": {
            "total": len(checks),
            "passed": passed_count,
            "failed": failed_count,
        },
        "seconds": round(time.monotonic() - started, 6),
    }


def main(argv: list[str] | None = None) -> int:
    def _handle_sig(_signum: int, _frame: object) -> None:
        raise SystemExit(143)

    signal.signal(signal.SIGTERM, _handle_sig)
    signal.signal(signal.SIGINT, _handle_sig)

    parser = Parser(description="Protocol Target Lab independent FTP verification client")
    parser.add_argument("--host", required=True)
    parser.add_argument("--port", required=True, type=int)
    parser.add_argument("--method", default="ALL")
    parser.add_argument("--path", default=SESSION_PATH)
    parser.add_argument("--config-json", required=True)
    parser.add_argument("--health", action="store_true")

    try:
        args = parser.parse_args(argv)
        config = validate_config(json.loads(args.config_json))
        report = execute(
            args.host,
            args.port,
            args.method,
            args.path,
            config,
            health=args.health,
        )
    except Exception as exc:
        print(
            json.dumps(
                {"passed": False, "error": str(exc)[:512], "checks": []},
                ensure_ascii=False,
            ),
            flush=True,
        )
        return 1

    print(json.dumps(report, ensure_ascii=False), flush=True)
    return 0 if report.get("passed") else 1


if __name__ == "__main__":
    sys.exit(main())
