# RTCP Receiver (`rtcp_receiver`) acceptance

`rtcp_receiver` is a project-owned standard-library Python RFC3550 RTCPv2
SR+SDES compound UDP structural receiver. It does not emit RR or ACK, require
`rtp_receiver`, decode media, or implement a complete RTP/RTCP session stack.

## Acceptance criteria

- Run as a non-root container (`65532:65532`) on host networking, binding only
  the configured IPv4 UDP endpoint (`bind_ip:port`, default `0.0.0.0:5005`) and
  a loopback-only read-only observer on `127.0.0.1:18082` (distinct from
  `rtp_receiver`'s `127.0.0.1:18081` so both receivers can run concurrently).
  No Docker socket, privileged mode, extra capabilities, or external observer
  exposure is used.
- Require literal `packet_profile: "sr-sdes"` with no implicit default. Accept
  only complete compounds starting with SR (`200`), containing only SR (`200`)
  and SDES (`202`), and providing a nonempty UTF-8 CNAME matching the primary
  SR SSRC. Validate version, word lengths, RC/SC, SDES TLVs/END/alignment,
  CNAME uniqueness/consistency, and final-subpacket padding across the entire
  compound before committing any accepted event or source state.
- Before readiness confirmation or built-in verification, bind observer access
  to the exact owned running container via `PLAB_RUNTIME_ID` label/env nonce,
  container `Id`, `Pid`, and `StartedAt`. Sample `boot_id` and `counter`, send
  fresh nonce-bearing SR+SDES compounds to the configured UDP endpoint, and
  require a later actual receive event whose full raw SHA-256 and parsed
  primary SR/CNAME fields match the sent bytes. HTTP 200 and successful UDP
  send alone must never pass; replacing or stopping the source container
  invalidates the verification result.
- `SR_SDES`, `REPORT_BLOCKS`, `SDES_ITEMS`, and `PADDING` run twice each (`ALL`
  produces 8 checks), and every public case packet fits within capacity `64`.
- Independently verify `RC=31`/`SC=31`, CNAME beyond summary caps,
  conflicting/invalid CNAME, unknown SDES items, malformed trailing subpackets,
  nonzero packet padding versus zero SDES alignment octets, full-capacity
  `65504`-byte compounds, byte-bounded observer replies, and negative observer
  conditions (stale counter, wrong `boot_id`/`runtime_id`, wrong hash/fields,
  or unexpected UDP replies).
- Configuration capacity accepts `64`–`65507` complete UDP bytes (max legal
  aligned RTCP compound `65504`). Recent events (256), source states (128), log
  queue (256), previews (128 B), observer connections (8), absolute request
  deadline (1 s), and response size (64 KiB) remain bounded with explicit
  eviction/drop counters. NTP words are uint32 with exact `ntp64_hex`; sender
  packet/octet counters remain separate from actual receiver traffic counts.
- Web UI and `plabctl` (`describe rtcp_receiver`, `schema rtcp_receiver`,
  `invoke rtcp_receiver`, `logs rtcp_receiver`) preserve separate saved and
  applied snapshots, support start/stop/restart, actual state, logs, and
  disposable tests, and adopt owned running containers across manager restarts
  without silently applying pending drafts.

## Delivery boundary

Build the manager and `rtcp_receiver` image offline (`make images ROLE=rtcp_receiver`,
`make role-assets ROLE=rtcp_receiver`), verify exported asset digests and
embedded Web/CLI catalogs, and run a real separate-node UDP receive check.
Describe the loopback observation channel separately from the RTCP UDP data
path. Preserve unrelated containers and manual listeners throughout deployment.
Manager restart recovery is required; whole-host reboot, Docker daemon changes,
audio/video playback, physical link performance, and a complete multimedia/RTCP
session stack are outside this role's scope.
