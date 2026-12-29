#!/usr/bin/env python3
"""Bounded RFC 959 FTP server worker backed by unmodified pyftpdlib."""
from __future__ import annotations

import argparse
import errno
import hmac
import importlib.metadata
import json
import logging
import os
from pathlib import Path
import signal
import sys
import tempfile
import time
from typing import Any

from pyftpdlib.authorizers import DummyAuthorizer
from pyftpdlib.exceptions import AuthenticationFailed, FilesystemError, _FileReadWriteError
from pyftpdlib.filesystems import AbstractedFS
from pyftpdlib.handlers import DTPHandler, FTPHandler
from pyftpdlib.servers import FTPServer

from ftp_config import (
    FIXTURE_PUB_DIR,
    FIXTURE_PUB_HELLO_BYTES,
    FIXTURE_PUB_HELLO_PATH,
    FIXTURE_README_BYTES,
    FIXTURE_README_PATH,
    FIXTURE_SAMPLE_BYTES,
    FIXTURE_SAMPLE_PATH,
    MAX_ROOT_ENTRIES,
    redacted_config,
    validate_config,
)

BOUNDED_TEXT_LEN = 128
CONTROL_IDLE_TIMEOUT = 60
DATA_IDLE_TIMEOUT = 30
MIN_TOTAL_QUOTA_BYTES = 2 * 1024 * 1024
MAX_TOTAL_QUOTA_CAP = 8 * 1024 * 1024
POLL_SLICE_SECONDS = 0.25


def emit(event: str, **fields: object) -> None:
    """Emit a single-line structured JSON event on stdout (single-threaded ioloop)."""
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


def suppress_library_logs() -> None:
    """Prevent pyftpdlib from attaching default stderr stream handlers."""
    lib_logger = logging.getLogger("pyftpdlib")
    lib_logger.handlers.clear()
    lib_logger.addHandler(logging.NullHandler())
    lib_logger.setLevel(logging.CRITICAL + 1)
    lib_logger.propagate = False


def seed_fixture_tree(root: Path) -> set[str]:
    """Populate the isolated temporary root directory with deterministic read fixtures."""
    readme = root / FIXTURE_README_PATH
    readme.write_bytes(FIXTURE_README_BYTES)
    sample = root / FIXTURE_SAMPLE_PATH
    sample.write_bytes(FIXTURE_SAMPLE_BYTES)
    pub_dir = root / FIXTURE_PUB_DIR
    pub_dir.mkdir(exist_ok=True)
    pub_hello = root / FIXTURE_PUB_HELLO_PATH
    pub_hello.write_bytes(FIXTURE_PUB_HELLO_BYTES)
    return {
        os.path.realpath(str(readme)),
        os.path.realpath(str(sample)),
        os.path.realpath(str(pub_hello)),
    }


def scan_root_usage(root: str) -> tuple[int, int]:
    """Return (entry_count, total_file_bytes) inside the isolated root directory."""
    entries = 0
    total_bytes = 0
    for dirpath, dirnames, filenames in os.walk(root):
        entries += len(dirnames) + len(filenames)
        for name in filenames:
            try:
                total_bytes += os.path.getsize(os.path.join(dirpath, name))
            except OSError:
                continue
    return entries, total_bytes


class LabAuthorizer(DummyAuthorizer):
    """Constant-time credential authorizer that never logs plaintext passwords."""

    def validate_authentication(self, username: str, password: str, handler: Any) -> None:
        if not self.has_user(username):
            if username == "anonymous":
                raise AuthenticationFailed("Anonymous access not allowed.")
            raise AuthenticationFailed("Authentication failed.")
        if username != "anonymous":
            expected = str(self.user_table[username]["pwd"])
            if not hmac.compare_digest(password.encode("utf-8"), expected.encode("utf-8")):
                raise AuthenticationFailed("Authentication failed.")


class BoundedFile:
    """File wrapper enforcing per-file byte limits and total lab root quota during uploads."""

    def __init__(
        self,
        fd: Any,
        *,
        name: str,
        root: str,
        seeded_files: set[str],
        max_file_bytes: int,
        max_total_bytes: int,
        created_new: bool,
    ) -> None:
        self._fd = fd
        self.name = name
        self._root = root
        self._seeded_files = seeded_files
        self._max_file_bytes = max_file_bytes
        self._max_total_bytes = max_total_bytes
        self.created_new = created_new
        self.quota_exceeded = False
        try:
            self._size = os.fstat(fd.fileno()).st_size
        except OSError:
            self._size = 0
        self._initial_size = self._size

    @property
    def initial_size(self) -> int:
        return self._initial_size

    @property
    def closed(self) -> bool:
        return bool(self._fd.closed)

    def fileno(self) -> int:
        return int(self._fd.fileno())

    def tell(self) -> int:
        return int(self._fd.tell())

    def flush(self) -> None:
        self._fd.flush()

    def seek(self, offset: int, whence: int = 0) -> int:
        if whence == os.SEEK_SET and offset > self._max_file_bytes:
            self.quota_exceeded = True
            raise OSError(errno.EFBIG, "File offset exceeds configured max_file_bytes")
        return int(self._fd.seek(offset, whence))

    def read(self, size: int = -1) -> bytes:
        return bytes(self._fd.read(size))

    def write(self, data: bytes) -> int:
        pos = self._fd.tell()
        projected = max(self._size, pos + len(data))
        if projected > self._max_file_bytes:
            self.quota_exceeded = True
            raise OSError(errno.EFBIG, "File exceeds configured max_file_bytes")
        delta = max(0, projected - self._size)
        if delta > 0:
            _, current_total = scan_root_usage(self._root)
            if current_total + delta > self._max_total_bytes:
                self.quota_exceeded = True
                raise OSError(errno.ENOSPC, "FTP isolated root quota exceeded")
        written = int(self._fd.write(data))
        # Flush immediately so os.path.getsize() inside scan_root_usage() reflects exact
        # bytes written on the next chunk and cannot overshoot max_total_bytes due to buffering.
        self._fd.flush()
        self._size = max(self._size, pos + written)
        return written

    def rollback(self) -> str:
        """Undo an aborted/incomplete write without corrupting pre-existing files."""
        real = os.path.realpath(self.name)
        if not real.startswith(self._root + os.sep):
            return "ignored"
        if self.created_new:
            if not self._fd.closed:
                try:
                    self._fd.close()
                except OSError:
                    pass
            if real not in self._seeded_files:
                try:
                    os.unlink(real)
                except OSError:
                    pass
                return "unlinked"
            return "preserved"
        # Pre-existing file (e.g. APPE or REST+STOR): restore exact pre-transfer length.
        if not self._fd.closed:
            self._fd.flush()
            self._fd.truncate(self._initial_size)
            self._fd.flush()
        else:
            os.truncate(real, self._initial_size)
        self._size = self._initial_size
        return "truncated"

    def close(self) -> None:
        self._fd.close()


class LabDTPHandler(DTPHandler):
    """DTPHandler translating quota OSErrors into RFC 959 552 replies."""

    timeout = DATA_IDLE_TIMEOUT

    def handle_error(self) -> None:
        try:
            raise
        except _FileReadWriteError as err:
            cause = err.__cause__
            cause_errno = getattr(cause, "errno", None) if cause is not None else err.errno
            if cause_errno in (errno.EFBIG, errno.ENOSPC) or getattr(
                self.file_obj, "quota_exceeded", False
            ):
                self._resp = (
                    "552 Requested file action aborted; exceeded storage allocation.",
                    logging.getLogger("pyftpdlib").warning,
                )
                self.close()
                return
        except Exception:
            pass
        super().handle_error()


def make_bounded_fs(
    max_file_bytes: int,
    max_total_bytes: int,
    max_entries: int,
    seeded_files: set[str],
) -> type[AbstractedFS]:
    """Build an AbstractedFS subclass enforcing bounded upload sizes and entry counts."""

    class BoundedFS(AbstractedFS):
        def _check_entry_budget(self, target_path: str) -> None:
            if os.path.exists(target_path):
                return
            entries, _ = scan_root_usage(self.root)
            if entries >= max_entries:
                raise FilesystemError("Lab root entry quota exceeded")

        def open(self, filename: str, mode: str) -> Any:
            writing = any(flag in mode for flag in ("w", "a", "+", "x"))
            if not writing:
                return super().open(filename, mode)
            existed = os.path.exists(filename)
            self._check_entry_budget(filename)
            raw_fd = super().open(filename, mode)
            wrapped = BoundedFile(
                raw_fd,
                name=filename,
                root=self.root,
                seeded_files=seeded_files,
                max_file_bytes=max_file_bytes,
                max_total_bytes=max_total_bytes,
                created_new=not existed,
            )
            if self.cmd_channel is not None:
                self.cmd_channel._last_write_file = wrapped
            return wrapped

        def mkstemp(self, suffix: str = "", prefix: str = "", dir: str | None = None, mode: str = "wb") -> Any:
            entries, _ = scan_root_usage(self.root)
            if entries >= max_entries:
                raise FilesystemError("Lab root entry quota exceeded")
            raw_fd = super().mkstemp(suffix=suffix, prefix=prefix, dir=dir, mode=mode)
            wrapped = BoundedFile(
                raw_fd,
                name=raw_fd.name,
                root=self.root,
                seeded_files=seeded_files,
                max_file_bytes=max_file_bytes,
                max_total_bytes=max_total_bytes,
                created_new=True,
            )
            if self.cmd_channel is not None:
                self.cmd_channel._last_write_file = wrapped
            return wrapped

        def mkdir(self, path: str) -> None:
            self._check_entry_budget(path)
            super().mkdir(path)

    return BoundedFS


def build_handler(
    config: dict[str, object],
    root_dir: str,
    seeded_files: set[str],
) -> type[FTPHandler]:
    """Configure an unmodified pyftpdlib FTPHandler subclass for this instance."""
    max_file_bytes = int(config["max_file_bytes"])  # type: ignore[arg-type]
    max_total_bytes = min(MAX_TOTAL_QUOTA_CAP, max(max_file_bytes * 8, MIN_TOTAL_QUOTA_BYTES))

    authorizer = LabAuthorizer()
    user_perm = "elradfmw" if bool(config["allow_write"]) else "elr"
    authorizer.add_user(
        str(config["username"]),
        str(config["password"]),
        root_dir,
        perm=user_perm,
        msg_login="Login successful.",
        msg_quit="Goodbye.",
    )
    if bool(config["anonymous_enabled"]):
        authorizer.add_anonymous(
            root_dir,
            perm="elr",
            msg_login="Anonymous login successful.",
            msg_quit="Goodbye.",
        )

    bounded_fs_cls = make_bounded_fs(max_file_bytes, max_total_bytes, MAX_ROOT_ENTRIES, seeded_files)
    passive_start = int(config["passive_port_start"])  # type: ignore[arg-type]
    passive_end = int(config["passive_port_end"])  # type: ignore[arg-type]
    masquerade = str(config["masquerade_address"]) or None

    class LabFTPHandler(FTPHandler):
        timeout = CONTROL_IDLE_TIMEOUT
        auth_failed_timeout = 0.05

        def _peer(self) -> list[object]:
            return [bounded(self.remote_ip, 64), int(self.remote_port)]

        def _rel_path(self, path: str) -> str:
            try:
                rel = os.path.relpath(os.path.realpath(path), root_dir)
                return "/" if rel == "." else "/" + rel.replace("\\", "/")
            except ValueError:
                return bounded(path, 96)

        def log(self, msg: str, logfun: Any = None) -> None:
            # Suppress pyftpdlib plain-text logs; emit structured redacted JSON via callbacks.
            return

        def logline(self, msg: str, logfun: Any = None) -> None:
            return

        def log_cmd(self, cmd: str, arg: str, respcode: int, respstr: str) -> None:
            cmd_upper = cmd.strip().upper()
            safe_arg = "[REDACTED]" if cmd_upper == "PASS" else bounded(arg, 96)
            emit(
                "command",
                peer=self._peer(),
                user=bounded(self.username or "", 64),
                cmd=cmd_upper,
                arg=safe_arg,
                code=int(respcode),
            )

        def log_transfer(
            self,
            cmd: str,
            filename: str,
            receive: bool,
            completed: bool,
            elapsed: float,
            bytes: int,
        ) -> None:
            emit(
                "transfer",
                peer=self._peer(),
                user=bounded(self.username or "", 64),
                cmd=bounded(cmd, 16),
                path=self._rel_path(filename),
                direction="upload" if receive else "download",
                completed=bool(completed),
                bytes=int(bytes),
                seconds=round(float(elapsed), 4),
            )

        def on_connect(self) -> None:
            emit("connect", peer=self._peer())

        def on_disconnect(self) -> None:
            emit("disconnect", peer=self._peer(), user=bounded(self.username or "", 64))

        def on_login(self, username: str) -> None:
            emit(
                "auth_attempt",
                peer=self._peer(),
                user=bounded(username, 64),
                anonymous=username == "anonymous",
                authenticated=True,
            )

        def on_login_failed(self, username: str, password: str) -> None:
            # Never inspect or emit password.
            del password
            emit(
                "auth_attempt",
                peer=self._peer(),
                user=bounded(username, 64),
                anonymous=username == "anonymous",
                authenticated=False,
            )

        def on_logout(self, username: str) -> None:
            emit("logout", peer=self._peer(), user=bounded(username, 64))

        def on_file_received(self, file: str) -> None:
            self._last_write_file = None

        def on_incomplete_file_received(self, file: str) -> None:
            # Roll back partial or quota-rejected writes: truncate pre-existing files (including
            # seeded fixtures) back to their pre-transfer size, or unlink newly created partials.
            real = os.path.realpath(file)
            tracked = getattr(self, "_last_write_file", None)
            self._last_write_file = None
            action: str | None = None
            if tracked is not None and os.path.realpath(tracked.name) == real:
                try:
                    action = tracked.rollback()
                except OSError:
                    action = None
            elif real not in seeded_files and real.startswith(root_dir + os.sep):
                try:
                    os.unlink(real)
                    action = "unlinked"
                except OSError:
                    action = None
            if action:
                emit(
                    "upload_aborted_cleanup",
                    peer=self._peer(),
                    user=bounded(self.username or "", 64),
                    path=self._rel_path(real),
                    action=action,
                )

    LabFTPHandler.authorizer = authorizer
    LabFTPHandler.banner = str(config["banner"])
    LabFTPHandler.passive_ports = range(passive_start, passive_end + 1)
    LabFTPHandler.masquerade_address = masquerade
    LabFTPHandler.abstracted_fs = bounded_fs_cls
    LabFTPHandler.dtp_handler = LabDTPHandler
    return LabFTPHandler


class LabFTPServer(FTPServer):
    """FTPServer enforcing max_connections on active client control sessions."""

    def _accept_new_cons(self) -> bool:
        if not self.max_cons:
            return True
        # Workaround: upstream pyftpdlib FTPServer._accept_new_cons() checks
        # len(self.ioloop.socket_map) <= self.max_cons, which includes the server
        # listener socket plus PASV/DTP data sockets and therefore rejects even the
        # first client when max_connections=1. self.ip_map contains one entry per
        # accepted control session (appended right before _accept_new_cons() runs).
        # Do NOT remove this override or max_connections=1 and concurrent PASV transfers
        # will spuriously return 421.
        return len(self.ip_map) <= self.max_cons


def build_server(config: dict[str, object], root_dir: str, seeded_files: set[str]) -> FTPServer:
    """Create and bind an FTPServer instance with the validated configuration."""
    suppress_library_logs()
    handler = build_handler(config, root_dir, seeded_files)
    bind_ip = str(config["bind_ip"])
    port = int(config["port"])  # type: ignore[arg-type]
    max_connections = int(config["max_connections"])  # type: ignore[arg-type]
    server = LabFTPServer((bind_ip, port), handler)
    server.max_cons = max_connections
    server.max_cons_per_ip = max_connections
    return server


def pyftpdlib_version() -> str:
    try:
        return importlib.metadata.version("pyftpdlib")
    except importlib.metadata.PackageNotFoundError:
        import pyftpdlib

        return str(getattr(pyftpdlib, "__ver__", "unknown"))


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Protocol Target Lab FTP Server worker")
    parser.add_argument("--config-json", required=True, help="JSON configuration object")
    args = parser.parse_args(argv)

    try:
        config = validate_config(json.loads(args.config_json))
    except Exception as exc:
        emit("config_error", error=bounded(exc, 256))
        return 2

    stop_requested = False

    def handle_signal(_signum: int, _frame: object) -> None:
        # Async-signal-safe: only flip a boolean flag; never acquire locks or write stdout here.
        nonlocal stop_requested
        stop_requested = True

    signal.signal(signal.SIGTERM, handle_signal)
    signal.signal(signal.SIGINT, handle_signal)

    with tempfile.TemporaryDirectory(prefix="plab-ftp-root-") as tmp_root:
        root_path = Path(tmp_root).resolve()
        seeded_files = seed_fixture_tree(root_path)
        server: FTPServer | None = None
        try:
            server = build_server(config, str(root_path), seeded_files)
            emit(
                "listening",
                pyftpdlib_version=pyftpdlib_version(),
                config=redacted_config(config),
                fixtures=[FIXTURE_README_PATH, FIXTURE_SAMPLE_PATH, FIXTURE_PUB_HELLO_PATH],
            )
            while not stop_requested and server.ioloop.socket_map:
                server.ioloop.loop(timeout=POLL_SLICE_SECONDS, blocking=False)
        except OSError as exc:
            emit("bind_error", error=bounded(exc, 256))
            return 1
        finally:
            if server is not None:
                try:
                    server.close_all()
                except Exception:
                    pass
            emit("stopped")
    return 0


if __name__ == "__main__":
    sys.exit(main())
