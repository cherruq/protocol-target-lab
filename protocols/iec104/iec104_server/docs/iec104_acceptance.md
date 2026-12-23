# IEC 104 Server acceptance notes

Role `iec104_server` (protocol `iec104`) provides Web and `plabctl`
configuration, real Docker lifecycle management, bounded SSE logs, restart
adoption, and same-image disposable verification. Image
`protocol-target-lab/iec104:0.1.1` runs `c104 2.2.1` rebuilt offline from its
complete public source archive with the `cs104-incremental-length-read-v1`
compatibility patch.

## Native TCP framing correction

The upstream `c104 2.2.1` wheel's bundled `lib60870-C` receiver disconnects if
TCP delivers only start byte `0x68` before the length byte. The minimal project
patch retains `recvBufPos = 1` when the nonblocking length read returns zero,
waiting for subsequent bytes while preserving native disconnect on negative read
results. All other APCI/ASDU, sequence, timing, command, and confirmation logic
remains native.

Patch provenance, SHA-256 assertions, and the fail-closed application script
live under
`protocols/iec104/iec104_server/image/third-party/iec104/patches/`. Startup,
adoption, and verification preflight require matching `incremental-v1`,
`cs104-incremental-length-read-v1`, and `c104-version=2.2.1` image labels.

## Host networking, readiness, and protocol checks

- **Host-network isolation**: Containers run non-root (`65532:65532`) with
  `--network host` and private PID namespace (`PidMode` `""` or `"private"`),
  binding the configured `(bind_ip, port)` directly after `/proc/net/tcp{,6}`
  listener conflict preflight.
- **Fail-fast readiness**: Readiness probes verify container liveness, identity,
  and configuration/label match first before running a real `STARTDT`,
  `C_RD_NA_1` single-point read, and `STOPDT` handshake without comparing live
  mutable values against startup defaults.
- **CONNECT**: Verifies native `STARTDT`, `TESTFR`, and `STOPDT` confirmations
  using fragmented wire frames.
- **GI**: Covers every configured station, including a command-only station,
  requiring `COT=7` confirmation, exact configured monitoring data (`COT=20`),
  and `COT=10` termination.
- **READ**: Requires both actual monitoring data (`COT=5`, zero quality flags)
  and native `C_RD_NA_1` confirmation (`COT=7`) in either order, checking IEEE
  754 float32 equality on measured values.
- **COMMAND**: Reads current `single` state, sends direct `C_SC_NA_1` (`COT=6`),
  verifies native `COT=7` confirmation plus updated `READ` and `GI`, and
  restores and re-verifies the prior state within a reserved restoration budget.
  No synthetic command `ACT_TERM` is fabricated.

## Offline build and provenance

Complete public source archives, the unchanged official wheel (for provenance
and regression comparison only), the explicit patch, bundled upstream licenses
(`c104`, `lib60870-C`, `mbedtls`, `pybind11`), and offline build recipes are
stored under `protocols/iec104/iec104_server/image/` and copied into
`/usr/share/doc/protocol-target-lab-iec104/` inside the runtime image. Runtime
builds execute with `--network=none --pull=false` against the pinned Python base
and local `protocol-target-lab/iec104-build:2.2.1` builder image.

See [IEC 104 Server guide](iec104.md) for configuration and CLI usage.
