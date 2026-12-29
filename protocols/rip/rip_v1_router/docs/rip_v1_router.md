# RIPv1 Router (`rip_v1_router`)

Managed RFC 1058 RIPv1 peer running upstream `BIRD 2.20.1` (`version 1; version only on; mode broadcast;`) on an isolated `owned-data-l2` dual-bridge network (`10.240.51.0/24` by default, `router_ip=10.240.51.2`, `peer_ip=10.240.51.3`, observer TCP `18092`).

See [RIP Common Architecture](../../common/docs/rip_common.md) for image provenance, container capability boundaries, and kernel routing table isolation.
