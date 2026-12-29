# RIPv2 Router (`rip_v2_router`)

Managed RFC 2453 RIPv2 peer running upstream `BIRD 2.20.1` (`version 2; version only on; mode multicast;`) on an isolated `owned-data-l2` dual-bridge network (`10.240.52.0/24` by default, `router_ip=10.240.52.2`, `peer_ip=10.240.52.3`, observer TCP `18093`), supporting CIDR/VLSM prefixes (`/8`..`/30`), `224.0.0.9` multicast updates, and optional RFC 2453 plaintext authentication (redacted from logs, UI descriptions, connection info, and reports).

See [RIP Common Architecture](../../common/docs/rip_common.md) for image provenance, container capability boundaries, and kernel routing table isolation.
