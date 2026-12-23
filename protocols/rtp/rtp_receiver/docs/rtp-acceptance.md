# RTP Receiver (`rtp_receiver`) acceptance

`rtp_receiver` is a project-owned standard-library Python RFC3550 RTPv2 UDP
structural receiver with opaque payloads. It does not decode or play media,
implement RTCP session statistics, or generate RTP acknowledgements.

## Acceptance criteria

- Run as a non-root container (`65532:65532`) on host networking, binding only
  the configured IPv4 UDP endpoint (`bind_ip:port`, default `0.0.0.0:5004`) and
  a loopback-only read-only observer on `127.0.0.1:18081`. No Docker socket,
  privileged mode, extra capabilities, or external observer exposure is used.
- Before readiness confirmation or built-in verification, bind observer access
  to the exact owned running container via `PLAB_RUNTIME_ID` label/env nonce,
  container `Id`, `Pid`, and `StartedAt`. Sample `boot_id` and `counter`, send
  fresh nonce-bearing RTP packets to the configured UDP endpoint, and require a
  later actual receive event whose full raw/payload SHA-256 hashes and parsed
  fields match the sent bytes. HTTP 200, an open port, and successful UDP send
  are insufficient; replacing or stopping the source container invalidates the
  verification result.
- `BASIC`, `CSRC_EXTENSION`, `PADDING`, and `SEQUENCE` run twice each (`ALL`
  produces 8 checks). `SEQUENCE` covers `65534/65535/0/1` and a duplicate
  without treating wrap or duplication as malformed. Source/SSRC counts
  describe received data only; sequence gaps are not claimed as network loss
  and no unknown-clock jitter is computed.
- Independently verify empty 12-byte payloads, all 15 CSRCs, empty/opaque
  extensions, nonzero padding bytes, timestamp wrap, configured `max_packet_size`
  capacity, and malformed lengths/version/padding (including zero-byte UDP as
  `short_header`). Rejections must leave the service usable.
- Recent events (256), source states (128), log queue (256), previews (128 B),
  observer connections (8), absolute request deadline (1 s), and response size
  (64 KiB) remain bounded. Evictions and dropped log records are reported
  separately from received/rejected packet counts.
- Wrong observers, mismatched `runtime_id`, stale `boot_id`/`counter`,
  incorrect hashes/fields, unexpected UDP replies, or missing receive
  observations must fail.
- Web UI and `plabctl` (`describe rtp_receiver`, `schema rtp_receiver`,
  `invoke rtp_receiver`, `logs rtp_receiver`) preserve separate saved and
  applied snapshots, support start/stop/restart, actual state, logs, and
  disposable tests, and adopt owned running containers across manager restarts
  without silently applying pending drafts.

## Delivery boundary

Build the manager and `rtp_receiver` image offline (`make images ROLE=rtp_receiver`,
`make role-assets ROLE=rtp_receiver`), verify exported asset digests and
embedded Web/CLI catalogs, and run a real separate-node UDP receive check.
Describe the loopback observation channel separately from the RTP UDP data
path. Preserve unrelated containers and manual listeners throughout deployment.
Manager restart recovery is required; whole-host reboot, Docker daemon changes,
audio playback, physical link performance, and a complete multimedia/RTCP stack
are outside this role's scope.
