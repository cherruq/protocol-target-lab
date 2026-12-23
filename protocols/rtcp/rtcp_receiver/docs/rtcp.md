# RTCP Receiver (`rtcp_receiver`)

This role is an original Python standard-library RFC3550 RTCPv2 UDP structural
receiver for the finite SR+SDES compound profile (`sr-sdes`). It sends no
Receiver Report (RR) or acknowledgement and runs independently of
`rtp_receiver`. It does not implement a full RTCP session, feedback/congestion
control, media playback, jitter calculation, or network loss estimator.
GStreamer can be used separately as an independent acceptance oracle, never as
a runtime dependency.

## Configuration

```json
{"bind_ip": "0.0.0.0", "port": 5005, "max_packet_size": 2048, "packet_profile": "sr-sdes"}
```

- `bind_ip`: IPv4 unicast or wildcard (`0.0.0.0`); multicast and broadcast
  addresses are rejected.
- `port`: UDP port `1`–`65535` (default `5005`).
- `max_packet_size`: integer `64`–`65507` (default `2048`), counting complete
  UDP bytes. Because valid RTCP compound packets are four-byte aligned, the
  largest legal compound within capacity `65507` is `65504` bytes, while
  `65507` remains a valid capacity setting. Smaller valid compounds remain
  accepted when capacity is larger.
- `packet_profile`: required literal `"sr-sdes"` with no implicit default.
- Unknown or null fields, booleans in integer fields, and invalid types are
  rejected.

The non-root container (`USER 65532:65532`) runs on host networking
(`--network host`) and binds directly to the configured IPv4 address and UDP
port. The private read-only observer binds strictly to `127.0.0.1:18082` (kept
distinct from `rtp_receiver`'s `127.0.0.1:18081` so both roles can run
concurrently) and never listens on external interfaces. The receiver does not
open RTP port `5004` or depend on any other running role. No Docker socket or
host filesystem is mounted into the receiver or disposable verification client.

## Finite profile and complete validation

The first subpacket must be SR (`PT=200`), and this profile accepts only SR
(`200`) and SDES (`202`) subpackets. RR, BYE, APP, feedback, and reduced-size
RTCP are outside this profile; rejecting them as `unsupported_packet_type` or
`compound_first_not_sr` reflects profile scope, not that they are invalid RTCP
in general. The entire compound must validate before any accepted event or
source state is committed.

Every subpacket requires version 2 and a bounded length in 32-bit words minus
one; the complete datagram must be four-byte aligned. Only the final subpacket
may set the padding bit (`P`). Its padding octet count must be nonzero,
four-byte aligned, and cannot consume the common header; other padding octets
may be nonzero. SDES chunk END alignment is a separate rule and requires zero
alignment octets.

SR sender information and RC-dependent 24-byte report blocks must be complete.
Report blocks and additional profile-extension bytes are treated as opaque
bytes with original length, SHA-256, and a bounded preview. Sender packet and
octet counters are the sender's declared wire values, kept separate from actual
receiver counts; they do not assert that any RTP workspace transmitted those
packets. NTP timestamps are preserved as two uint32 words (`ntp_msw`,
`ntp_lsw`) and exact hexadecimal `ntp64_hex`, never a lossy 64-bit floating
point number.

SDES validates exact chunk count, SSRC, TLV lengths, END terminator, and
alignment. Unknown item types are preserved as opaque bytes rather than CNAME.
Each chunk permits at most one nonempty UTF-8 CNAME. The primary (first SR)
SSRC must have a matching CNAME; conflicting CNAMEs for that SSRC reject the
whole compound. Matching data is still extracted and validated even beyond the
displayed summary caps.

## Bounded actual receipt evidence

Accepted `event.rtcp` retains complete primary sender fields and matching
CNAME, plus their byte hashes. It reports true subpacket, SR, chunk, and item
totals, up to 8 subpacket summaries and 8 items matching the primary SSRC, and
explicit truncation flags. The complete raw SHA-256 is always retained.

The receiver holds the latest 256 observations, up to 128 source-tuple/primary
SSRC states, and a fixed 256-record stdout logger queue. All byte previews are
capped at 128 bytes. Evictions and dropped stdout log records are counted
separately. Malformed and out-of-profile datagrams produce bounded rejection
codes (`short_header`, `compound_unaligned`, `wrong_version`,
`packet_length_overrun`, `compound_first_not_sr`, `unsupported_packet_type`,
`padding_not_last`, `invalid_padding`, `sr_count_length`,
`truncated_sdes_chunk`, `invalid_sdes_alignment`, `truncated_sdes_item`,
`duplicate_cname`, `empty_cname`, `invalid_cname_utf8`, `conflicting_cname`,
`missing_sdes_end`, `sdes_trailing_data`, `compound_missing_cname`, or
`packet_too_large`) while the service continues running. `SIGTERM` closes
listeners and active observer connections before waiting for server shutdown;
unexpected listener or logger failures fail the worker so the manager surfaces
actual state.

`GET http://127.0.0.1:18082/v1/status` returns schema `1`, implementation
`stdlib-rfc3550-rtcp-v2`, fixed `packet_profile: "sr-sdes"`, random `boot_id`,
the container's `runtime_id` nonce, current `counter`, `udp_bound`,
`max_packet_size`, bounded stats, errors, and a byte-bounded source snapshot.

`GET http://127.0.0.1:18082/v1/observations?after=N&raw_sha256=H` reads actual
retained UDP events matching `event_id > after` and the full raw SHA-256. It is
strictly read-only and returns an ordered prefix of at most 16 events within a
64 KiB response budget without dropping fields from returned events. Request
headers are capped at 4096 bytes, each request has a 1-second absolute
deadline, and at most 8 observer connections are active concurrently.

During readiness probing and disposable verification, the manager binds the
observer strictly to the exact owned running container via its unique
`PLAB_RUNTIME_ID` label/environment nonce, container `Id`, `Pid`, and
`StartedAt`. The verification client samples `boot_id` and `counter`, sends
freshly randomized SR+SDES compounds to the configured UDP endpoint, and
requires fresh later observations (`event_id > after`) whose raw SHA-256 and
parsed SR/SDES fields match the exact sent bytes, while verifying no unexpected
UDP reply is emitted (`rtcp_reply_expected` is `false`).

## CLI and build commands

```bash
plabctl describe rtcp_receiver
plabctl schema rtcp_receiver
plabctl invoke rtcp_receiver --input request.json
plabctl logs rtcp_receiver --follow
```

Verification cases on path `session` (each packet fits within `max_packet_size: 64`):
- `SR_SDES`: primary SR and matching SDES CNAME
- `REPORT_BLOCKS`: SR with report block (`RC=1`) and matching SDES CNAME
- `SDES_ITEMS`: matching CNAME plus additional known/unknown SDES items
- `PADDING`: final SDES subpacket with nonzero 4-byte padding
- `ALL`: runs all four cases for 2 rounds each (8 checks)

Build and export the runtime image offline (after `make fetch-deps`):

```bash
make images ROLE=rtcp_receiver
make role-assets ROLE=rtcp_receiver
```

The image uses only the Python 3.12 standard library on the locked public base
digest recorded in `image/base-image.lock` and `image/dependencies.lock.json`.
No external pip packages, wheels, or compilers are required. Original sources
use MIT and the image declares `MIT AND Python-2.0`, preserving base OS and
CPython notices under `/usr/share/doc`.

Independent acceptance can feed identical SR+SDES bytes into GStreamer's
`rtpbin` session inspector and compare native SR fields and SDES CNAME against
the managed receiver's raw SHA-256 and parsed fields. This verifies those
vectors independently without bundling GStreamer or claiming media playback.
