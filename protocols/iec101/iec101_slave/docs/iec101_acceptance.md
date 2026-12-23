# IEC 101 Slave acceptance criteria

## Scope and boundaries

`iec101_slave` is an unbalanced IEC 60870-5-101 dual-channel software target backed by unmodified `lib60870-C 2.4.1` (commit `7a388e3e133999e1ca77ba7521d55d074b7cd2bc`) behind an internal raw PTY/TCP bridge. Both channels (`single` 1/1/1/1 and `double` 2/2/2/3) run simultaneously in one owned non-root container (`65532:65532`) on `--network host` with a private PID namespace, `Privileged=false`, and zero mounts or device mappings.

Out of scope: balanced link mode, command actuation, physical RS-232/485 electrical signaling/timing/parity verification, half-duplex bus arbitration, TLS, or secure authentication.

## Protocol verification

- Startup readiness probe verifies container liveness, ownership, private `PidMode`, `Privileged=false`, empty mounts/devices, and `iec101` capability labels first, then concurrently runs Reset (`0x40`), Status (`0x49` -> FC11), and Class 2 (`0x7b` -> FC8 + `M_SP_NA_1` COT3 matching configured CA/OA/IOA/value/quality) against both channels within a 3-second absolute deadline, and re-verifies container `Pid`/`StartedAt` after the probe.
- Same-image independent master (`client.py`) executes `RESET_STATUS`, `CLASS2`, `GI`, and `STREAM` across two rounds per selected channel (`ALL`/`dual` = 16 checks with concurrent dual-channel sessions).
- `CLASS2` verifies startup spontaneous COT3 `M_SP_NA_1`, duplicate FCB cached replay, and exact-once queue consumption.
- `GI` verifies Class 1 `ACT_CON` (COT7), lazy Class 2 `M_SP_NA_1` (COT20), and Class 1 `ACT_TERM` (COT10); link ACK or `0xE5` alone never satisfies GI.
- `STREAM` verifies byte-fragmented frames (within the native ~300 ms character-read budget) and coalesced back-to-back Status frames followed by fragmented GI.
- Orderly TCP half-close waits for native child/PTY reclamation and clean EOF before slot reuse.

## Lifecycle and preflight

- Host-network preflight verifies both `(bind_ip, single.port)` and `(bind_ip, double.port)` against `/proc/net/tcp` and `/proc/net/tcp6`, excluding only socket inodes verified to belong to the currently owned `iec101_slave` container (checked under private `PidMode` with before/after `Pid`/`StartedAt`/`Id` consistency).
- A second TCP connection on an already occupied channel is promptly rejected without fabricating FT1.2 bytes.
- Unexpected native child death or critical supervisor failure exits non-zero after reaping child/PTY resources; `SIGTERM` exits cleanly with all children reaped.

## Local PTY helper (`iec101_serial.py`)

- Non-root unit tests (`test_iec101_serial.py`) verify IPv4/port validation, PID birth-ticks/UID/nonce/cmdline identity guards, exact-inode symlink cleanup, stale PID read-only status without signaling reused PIDs, bounded write buffers/deadlines, raw `9600/8/N/1` PTY framing, orderly half-close EOF wait, offline byte dropping without replay, and non-root rejection.

## Offline provenance

- `make verify-deps` confirms the locked Python 3.12 base image and `protocol-target-lab/iec101-build:2.4.1` builder image are local.
- `make images ROLE=iec101_slave` builds `protocol-target-lab/iec101:0.1.1` completely offline (`--network=none --pull=false`), verifying the SHA-256 of the bundled `lib60870` tarball before compiling `liblib60870.a` and `native_slave.c`.
- Redistributed runtime images and `make role-assets ROLE=iec101_slave` exports preserve the GPL-3.0-or-later source tarball, `COPYING`, `native_slave.c`, build recipes, lockfiles, and MIT Python sources.
