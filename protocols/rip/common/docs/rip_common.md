# RIP Protocol Common Architecture (`BIRD 2.20.1`)

The `rip` protocol provides two independent managed `Peer` roles sharing one offline-compiled `BIRD 2.20.1` runtime image (`protocol-target-lab/rip:0.1.0`, `PLAB_RIP_IMAGE`):

- `rip_v1_router`: RFC 1058 RIPv1 (`version 1; version only on; mode broadcast;`, classful IPv4 routes, UDP 520, observer TCP 18092).
- `rip_v2_router`: RFC 2453 RIPv2 (`version 2; version only on; mode multicast;`, CIDR/VLSM masks, `224.0.0.9`, optional plaintext authentication, UDP 520, observer TCP 18093).

## Isolation & Security

- Each role owns an isolated internal dual-bridge (`management` + `data`) under `owned-data-l2` with Docker IPAM and host IPv4 route overlap preflight checks.
- Containers run with `--read-only`, private `/run/protocol-target-lab` tmpfs (`mode=0700`), `--ipc private`, private `PidMode`, `Privileged=false`, zero host port bindings, and minimal capabilities (`--cap-drop ALL --cap-add NET_BIND_SERVICE --cap-add NET_RAW`).
- `protocol kernel` is never rendered into `bird.conf`, guaranteeing BIRD never mutates container or host kernel routing tables.
- Live routes and neighbors are queried directly from `/run/protocol-target-lab/bird.ctl` over `AF_UNIX`, avoiding any `birdc` / `libreadline` runtime dependency.
