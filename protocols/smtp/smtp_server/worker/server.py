#!/usr/bin/env python3
"""Bounded RFC 5321 ESMTP server worker backed by unmodified aiosmtpd."""
from __future__ import annotations

import argparse
import asyncio
import hashlib
import hmac
import importlib.metadata
import json
import logging
import signal
import ssl
import sys
import time
from typing import Any
import warnings

from aiosmtpd.smtp import SMTP, AuthResult, LoginPassword

from smtp_config import redacted_config, tls_file, validate_config

MAX_RCPTS_PER_MESSAGE = 32
SESSION_TIMEOUT_SECONDS = 30.0
BOUNDED_TEXT_LEN = 128


def emit(event: str, **fields: object) -> None:
    """Emit a single-line structured JSON event on stdout (asyncio single-threaded)."""
    print(
        json.dumps(
            {"time_ns": time.time_ns(), "event": event, **fields},
            separators=(",", ":"),
            ensure_ascii=False,
        ),
        flush=True,
    )


def bounded(value: object, limit: int = BOUNDED_TEXT_LEN) -> str:
    text = str(value)
    return text.encode("utf-8", errors="replace")[:limit].decode("utf-8", errors="replace")


def peer_info(peer: object) -> list[object] | None:
    if isinstance(peer, (tuple, list)) and len(peer) >= 2:
        return [bounded(peer[0], 64), int(peer[1]) if isinstance(peer[1], int) else 0]
    return None


def make_tls_context() -> ssl.SSLContext:
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.minimum_version = ssl.TLSVersion.TLSv1_2
    context.load_cert_chain(certfile=str(tls_file("lab.crt")), keyfile=str(tls_file("lab.key")))
    return context


class LabAuthenticator:
    """Constant-time PLAIN/LOGIN credential verifier that never logs secrets."""

    def __init__(self, username: str, password: str) -> None:
        self._username = username.encode("utf-8")
        self._password = password.encode("utf-8")

    def __call__(
        self,
        server: SMTP,
        session: Any,
        envelope: Any,
        mechanism: str,
        auth_data: Any,
    ) -> AuthResult:
        if not isinstance(auth_data, LoginPassword):
            emit(
                "auth_attempt",
                peer=peer_info(getattr(session, "peer", None)),
                mechanism=bounded(mechanism, 32),
                authenticated=False,
                tls=bool(getattr(session, "ssl", None)),
            )
            return AuthResult(success=False, handled=False)

        user_ok = hmac.compare_digest(auth_data.login, self._username)
        pass_ok = hmac.compare_digest(auth_data.password, self._password)
        ok = user_ok and pass_ok
        emit(
            "auth_attempt",
            peer=peer_info(getattr(session, "peer", None)),
            mechanism=bounded(mechanism, 32),
            authenticated=ok,
            tls=bool(getattr(session, "ssl", None)),
        )
        if ok:
            return AuthResult(success=True)
        return AuthResult(success=False, handled=False)


class LabSmtpHandler:
    """Bounded in-memory sink handler for deterministic SMTP target testing."""

    def __init__(self, config: dict[str, object]) -> None:
        self.config = config

    async def handle_EHLO(
        self,
        server: SMTP,
        session: Any,
        envelope: Any,
        hostname: str,
        responses: list[str],
    ) -> list[str]:
        session.host_name = hostname
        filtered = list(responses)
        if self.config["auth_mode"] == "none":
            filtered = [
                line
                for line in filtered
                if not line.startswith("250-AUTH") and not line.startswith("250 AUTH")
            ]
        emit(
            "ehlo",
            peer=peer_info(getattr(session, "peer", None)),
            client_hostname=bounded(hostname, 128),
            tls=bool(getattr(session, "ssl", None)),
        )
        return filtered

    def handle_STARTTLS(self, server: SMTP, session: Any, envelope: Any) -> bool:
        ssl_obj = server.transport.get_extra_info("ssl_object") if server.transport else None
        tls_version = ssl_obj.version() if ssl_obj is not None else None
        cipher = ssl_obj.cipher() if ssl_obj is not None else None
        emit(
            "starttls_upgraded",
            peer=peer_info(getattr(session, "peer", None)),
            version=tls_version,
            cipher=cipher[0] if cipher else None,
        )
        return True

    async def handle_MAIL(
        self,
        server: SMTP,
        session: Any,
        envelope: Any,
        address: str,
        mail_options: list[str],
    ) -> str:
        envelope.mail_from = address
        envelope.mail_options.extend(mail_options)
        return "250 OK"

    async def handle_RCPT(
        self,
        server: SMTP,
        session: Any,
        envelope: Any,
        address: str,
        rcpt_options: list[str],
    ) -> str:
        if self.config["response_mode"] == "reject_rcpt":
            emit(
                "rcpt_rejected",
                peer=peer_info(getattr(session, "peer", None)),
                mail_from=bounded(envelope.mail_from or "", 128),
                rcpt_to=bounded(address, 128),
                code=550,
                response_mode="reject_rcpt",
            )
            return "550 5.1.1 Mailbox unavailable"
        if len(envelope.rcpt_tos) >= MAX_RCPTS_PER_MESSAGE:
            emit(
                "rcpt_rejected",
                peer=peer_info(getattr(session, "peer", None)),
                code=452,
                reason="too_many_recipients",
            )
            return "452 4.5.3 Too many recipients"
        envelope.rcpt_tos.append(address)
        envelope.rcpt_options.extend(rcpt_options)
        return "250 OK"

    async def handle_DATA(self, server: SMTP, session: Any, envelope: Any) -> str:
        raw = envelope.original_content
        if isinstance(raw, str):
            raw_bytes = raw.encode("utf-8", errors="replace")
        elif isinstance(raw, (bytes, bytearray)):
            raw_bytes = bytes(raw)
        else:
            raw_bytes = b""

        size = len(raw_bytes)
        digest = hashlib.sha256(raw_bytes).hexdigest()
        mail_from = bounded(envelope.mail_from or "", 128)
        rcpt_count = len(envelope.rcpt_tos)
        rcpts_preview = [bounded(addr, 128) for addr in envelope.rcpt_tos[:5]]

        # Immediately discard payload so memory stays bounded and no mail is retained or relayed.
        envelope.content = b""
        envelope.original_content = b""

        if self.config["response_mode"] == "tempfail_data":
            emit(
                "message_tempfailed",
                peer=peer_info(getattr(session, "peer", None)),
                mail_from=mail_from,
                rcpt_count=rcpt_count,
                rcpts_preview=rcpts_preview,
                bytes=size,
                sha256=digest,
                code=451,
                authenticated=bool(getattr(session, "authenticated", False)),
                tls=bool(getattr(session, "ssl", None)),
            )
            return "451 4.3.0 Temporary local problem, please try again"

        emit(
            "message_accepted",
            peer=peer_info(getattr(session, "peer", None)),
            mail_from=mail_from,
            rcpt_count=rcpt_count,
            rcpts_preview=rcpts_preview,
            bytes=size,
            sha256=digest,
            code=250,
            authenticated=bool(getattr(session, "authenticated", False)),
            tls=bool(getattr(session, "ssl", None)),
        )
        return "250 2.0.0 Message accepted for delivery"


class LabSMTP(SMTP):
    """aiosmtpd SMTP protocol with bounded concurrent connection tracking."""

    def __init__(
        self,
        handler: LabSmtpHandler,
        active: set[LabSMTP],
        max_connections: int,
        **kwargs: Any,
    ) -> None:
        self._lab_active = active
        self._lab_max_connections = max_connections
        self._lab_rejected = False
        self._lab_connection_closed = False
        super().__init__(handler, **kwargs)

    def _release_slot(self) -> None:
        self._lab_active.discard(self)

    def connection_made(self, transport: asyncio.BaseTransport) -> None:
        # STARTTLS upgrades invoke connection_made a second time on the same protocol instance
        # once _original_transport is set; do not double-count or reject an active session.
        if self._original_transport is not None:
            try:
                super().connection_made(transport)
            except BaseException:
                self._release_slot()
                raise
            return
        if len(self._lab_active) >= self._lab_max_connections:
            self._lab_rejected = True
            emit(
                "connection_rejected",
                reason="max_connections",
                limit=self._lab_max_connections,
                peer=peer_info(transport.get_extra_info("peername")),
            )
            try:
                if hasattr(transport, "write"):
                    transport.write(b"421 4.7.0 Too many connections, try again later\r\n")
            finally:
                transport.close()
            return
        self._lab_rejected = False
        self._lab_connection_closed = False
        self._lab_active.add(self)
        try:
            super().connection_made(transport)
        except BaseException:
            self._release_slot()
            raise
        # Guard against Python 3.12 SSLProtocol failing a STARTTLS handshake before STATE_CON_MADE
        # without invoking LabSMTP.connection_lost: always release the slot when _handle_client ends.
        handler_task = getattr(self, "_handler_coroutine", None)
        if handler_task is not None:
            handler_task.add_done_callback(lambda _task: self._release_slot())

    def connection_lost(self, error: Exception | None) -> None:
        try:
            if self._lab_rejected or self._lab_connection_closed:
                return
            self._lab_connection_closed = True
            super().connection_lost(error)
        finally:
            self._release_slot()


def aiosmtpd_version() -> str:
    try:
        return importlib.metadata.version("aiosmtpd")
    except importlib.metadata.PackageNotFoundError:
        import aiosmtpd

        return getattr(aiosmtpd, "__version__", "1.4.6")


def build_protocol_factory(
    config: dict[str, object],
    active: set[LabSMTP],
    tls_context: ssl.SSLContext | None,
    version: str,
):
    handler = LabSmtpHandler(config)
    auth_mode = str(config["auth_mode"])
    authenticator = (
        LabAuthenticator(str(config["username"]), str(config["password"]))
        if auth_mode != "none"
        else None
    )
    auth_exclude = ("PLAIN", "LOGIN") if auth_mode == "none" else ()
    max_connections = int(config["max_connections"])  # type: ignore[arg-type]
    max_message_bytes = int(config["max_message_bytes"])  # type: ignore[arg-type]
    hostname = str(config["hostname"])
    ident = f"Protocol Target Lab SMTP (aiosmtpd {version})"

    def factory() -> LabSMTP:
        return LabSMTP(
            handler,
            active=active,
            max_connections=max_connections,
            data_size_limit=max_message_bytes,
            hostname=hostname,
            ident=ident,
            tls_context=tls_context,
            require_starttls=False,
            timeout=SESSION_TIMEOUT_SECONDS,
            auth_required=(auth_mode == "required"),
            auth_require_tls=False,
            auth_exclude_mechanism=auth_exclude,
            authenticator=authenticator,
        )

    return factory


async def serve(
    config: dict[str, object],
    ready_callback=None,
    install_signals: bool = True,
) -> None:
    version = aiosmtpd_version()
    tls_context = make_tls_context() if bool(config["starttls_enabled"]) else None
    active: set[LabSMTP] = set()
    stop_event = asyncio.Event()
    received_signal: dict[str, int | None] = {"num": None}

    loop = asyncio.get_running_loop()

    def request_stop(signum: int) -> None:
        # Registered via loop.add_signal_handler, so execution happens safely on the event loop.
        received_signal["num"] = signum
        stop_event.set()

    if install_signals:
        for sig in (signal.SIGTERM, signal.SIGINT):
            loop.add_signal_handler(sig, request_stop, int(sig))

    factory = build_protocol_factory(config, active, tls_context, version)
    server = await loop.create_server(
        factory,
        host=str(config["bind_ip"]),
        port=int(config["port"]),  # type: ignore[arg-type]
        reuse_address=True,
    )
    bound_port = server.sockets[0].getsockname()[1] if server.sockets else int(config["port"])  # type: ignore[arg-type]

    emit(
        "smtp_server_ready",
        implementation="aiosmtpd",
        version=version,
        bound_port=bound_port,
        config=redacted_config(config),
    )
    if ready_callback is not None:
        ready_callback(bound_port, stop_event)

    try:
        await stop_event.wait()
        if received_signal["num"] is not None:
            emit("shutdown_requested", signal=received_signal["num"])
    finally:
        server.close()
        for protocol in tuple(active):
            if protocol.transport is not None:
                protocol.transport.close()
            if getattr(protocol, "_original_transport", None) is not None:
                protocol._original_transport.close()
        await server.wait_closed()
        await asyncio.sleep(0)
        emit("smtp_server_stopped", active=len(active))


def suppress_library_logs() -> None:
    """Suppress aiosmtpd's mail.log logger so raw AUTH lines/credentials are never printed."""
    for name in ("mail.log", "aiosmtpd"):
        logger = logging.getLogger(name)
        logger.handlers.clear()
        logger.addHandler(logging.NullHandler())
        logger.setLevel(logging.CRITICAL)
        logger.propagate = False
    # Lab target intentionally supports testing AUTH without mandatory TLS (e.g. starttls_enabled=false);
    # suppress aiosmtpd's per-connection UserWarning so stderr stays clean.
    warnings.filterwarnings(
        "ignore",
        message=r"Requiring AUTH while not requiring TLS.*",
        category=UserWarning,
        module=r"aiosmtpd\.smtp",
    )


def main() -> int:
    suppress_library_logs()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--config-json", required=True, help="Validated SMTP server JSON configuration"
    )
    args = parser.parse_args()
    try:
        config = validate_config(json.loads(args.config_json))
        asyncio.run(serve(config))
    except (ValueError, TypeError, OSError, ssl.SSLError) as exc:
        emit("configuration_error", error=bounded(exc, 512))
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
