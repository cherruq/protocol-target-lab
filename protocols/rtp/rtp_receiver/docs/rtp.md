# RTP Receiver (`rtp_receiver`)

This role is an original Python standard-library RFC3550 RTPv2 UDP structural
receiver with a bounded loopback-only read-only observation interface. Payload
bytes are opaque. It sends no RTP acknowledgement and provides no media
decoding, playback, RTCP feedback, session negotiation, jitter calculation, or
network loss estimate. GStreamer can be used separately as an independent
acceptance oracle, never as a runtime dependency.

## Configuration

```json
{"bind_ip": "0.0.0.0", "port": 5004, "max_packet_size": 2048}
```

- `bind_ip`: IPv4 unicast or wildcard (`0.0.0.0`); multicast and broadcast
  addresses are rejected.
- `port`: UDP port `1`–`65535` (default `5004`).
- `max_packet_size`: integer `64`–`65507` (default `2048`). It limits the
  complete UDP payload, including RTP headers, CSRC entries, extensions, and
  padding. A valid 12-byte empty-payload RTP packet is still accepted; a
  zero-byte UDP datagram is rejected as `short_header`.
- Unknown or null fields, booleans in numeric fields, and invalid types are
  rejected.

The non-root container (`USER 65532:65532`) runs on host networking
(`--network host`) and binds directly to the configured IPv4 address and UDP
port. The private read-only observer binds strictly to `127.0.0.1:18081` and
never listens on external interfaces. The receiver does not open RTCP port
`5005`. No Docker socket or host filesystem is mounted into the receiver or
disposable verification client.

## What is received

The receiver validates version 2, the 12-byte fixed header, 0–15 CSRC entries,
the extension header and its declared 32-bit word count, and the final padding
count. The extension profile and content are opaque; RFC8285 subelements are
not interpreted. Padding may contain nonzero bytes and is removed exactly once
before payload hashing. Empty payloads and zero-word extensions are accepted.
Sequence and timestamp wrap, duplicate, and reordered packets remain valid
structures.

Each received UDP datagram produces either an accepted observation or a bounded
rejection with one of: `short_header`, `wrong_version`, `truncated_csrc`,
`truncated_extension_header`, `truncated_extension_data`, `invalid_padding`, or
`packet_too_large`. A malformed packet does not stop the service. Header
fields, payload length/hash, and extension metadata come directly from received
bytes.

A ring buffer retains the latest 256 observations; up to 128 source-tuple/SSRC
entries retain factual accepted counts, payload bytes, and first/latest
sequence and timestamp. Eviction is reported explicitly. These counters do not
claim packet loss or RFC3550 RTCP statistics. Original byte lengths and SHA-256
hashes are preserved; raw, payload, and extension previews are capped at 128
bytes. A fixed stdout logger queue holds at most 256 records; dropped log
records are counted separately.

There is no global duration, packet-count, or log-budget expiry. `SIGTERM`
closes both listeners and active observer connections with bounded cleanup.
Unexpected UDP/observer listener or logger failures fail the worker so the
manager can surface actual state. Docker log rotation bounds stdout history.

## Real receipt proof without an RTP ACK

`GET http://127.0.0.1:18081/v1/status` returns schema `1`, implementation
`stdlib-rfc3550-v2`, a random `boot_id`, the container's `runtime_id` nonce,
the current `counter`, `udp_bound`, `max_packet_size`, bounded stats, and
source snapshots. A successful status request alone does not prove RTP receipt.

`GET http://127.0.0.1:18081/v1/observations?after=N&raw_sha256=H` reads actual
retained UDP events. It cannot create, reset, or inject observations. Results
include `boot_id`, current counter, earliest retained event ID,
`matched_count`, `returned_count`, and `truncated`. Matching events are ordered
by event ID and capped at 16 per reply. Responses are capped at 64 KiB, request
headers at 4096 bytes, each request has a 1-second absolute deadline, and at
most 8 observer connections are active concurrently.

During readiness probing and disposable verification, the manager binds the
observer strictly to the exact owned running container via its unique
`PLAB_RUNTIME_ID` label/environment nonce, container `Id`, `Pid`, and
`StartedAt`. The client samples `boot_id` and `counter`, sends freshly
randomized RTP datagrams to the configured UDP endpoint, and requires fresh
later observations (`event_id > after`) whose raw SHA-256, payload SHA-256, and
parsed RTP fields match the exact sent bytes, while verifying no unexpected UDP
reply is emitted (`rtp_reply_expected` is `false`).

## CLI and build commands

```bash
plabctl describe rtp_receiver
plabctl schema rtp_receiver
plabctl invoke rtp_receiver --input request.json
plabctl logs rtp_receiver --follow
```

Verification cases on path `stream`:
- `BASIC`: fixed RTPv2 header and opaque payload (marker bit toggled across rounds)
- `CSRC_EXTENSION`: 3 CSRC entries and opaque header extension
- `PADDING`: nonzero padding octets stripped before payload hashing
- `SEQUENCE`: sequence wrap (`65534`, `65535`, `0`, `1`) plus duplicate (`65535`)
- `ALL`: runs all four cases for 2 rounds each (8 checks)

Build and export the runtime image offline (after `make fetch-deps`):

```bash
make images ROLE=rtp_receiver
make role-assets ROLE=rtp_receiver
```

The image uses only the Python 3.12 standard library on the locked public base
digest recorded in `image/base-image.lock` and `image/dependencies.lock.json`.
No external pip packages, wheels, or compilers are required. The original
wrapper/client code is MIT-licensed and the image declares `MIT AND Python-2.0`,
preserving base OS and CPython notices inside `/usr/share/doc`.

Independent acceptance can feed identical known PT0/PCMU RTP byte vectors to
GStreamer's `rtppcmudepay` and compare extracted mulaw bytes against the known
payload. This checks PCMU depayload behavior for those vectors without making
GStreamer a runtime dependency or claiming audio playback.
