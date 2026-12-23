# ARP Client Acceptance Criteria

This document records the verification contract for the `arp_client` role
(`protocol-target-lab/arp-client:0.3.0`).

## Unit and codec verification

- `protocols/arp/arp_client/worker/test_arp_client.py` executes 32 offline unit
  tests covering all 15 valid mode/scenario pairs, invalid combination
  rejection, finite round control (`send`/`get`), normal WHOIS discovery
  without explicit `server_mac`, strict reply validation, BPF filter readback
  contract, causal anchor matching, and budget enforcement.
- Backend Rust unit tests cover `shared/l2.rs` (Ethernet interface choice
  parsing, MAC/IPv4/interface validation, IPv4/IPv6 observer port overlap),
  `config.rs` (15 valid pairs, role collision set, bounded test budgets),
  `request.rs` (form-to-worker mapping, normal WHOIS optional `server_mac`,
  inclusive timing/count bounds), and `workspace.rs` (private form persistence
  with `0600` permissions, mutual exclusion, status reporting).
- Frontend unit tests cover form defaults, mode switching draft retention,
  interface source auto-fill, normal WHOIS payload normalization, budget
  calculation, and input validation.

## Container security and kernel socket proof

- Every execution container binds a unique 32-hex `PLAB_RUNTIME_ID` in both
  container label (`io.protocol-target-lab.arp-client-runtime-id`) and
  environment (`PLAB_RUNTIME_ID=...`).
- Container isolation is verified before and after observation:
  `Privileged=false`, `IpcMode="private"`, `PidMode` in `("", "private")`,
  `CapDrop=["ALL"]`, `CapAdd=["NET_RAW"]`, empty `Mounts`/`Devices`/`PortBindings`,
  and required capability schema labels (`request`, `response`, `client`,
  `control`, `finite`, `whois-discovery`, `observer`).
- Kernel socket proof confirms PID 1 owns exactly one `AF_PACKET` socket bound
  to the configured Ethernet interface with the 5-instruction ARP/RARP
  EtherType BPF filter (`SO_GET_FILTER` readback hash
  `4c5aa70c5e4491d80464cc65f5a5bbc5a041c913542e6e541f54b4c5b08be132`) and one
  TCP observer socket on port `18086` (`127.0.0.1:18086` in `host-interface`
  mode, container bridge IP in `docker-bridge` mode).

## Opt-in live integration checks

- `protocols/arp/arp_client/tests/arp_client_wire.py` counts actual emitted
  Ethernet/ARP frames on an isolated Docker bridge or controlled host veth pair
  for single send, repeated send, in-flight stop, and interrupted task cleanup.
- `protocols/arp/arp_client/tests/arp_client_workspace.py` exercises finite
  runs, stop timing, saved parameters, independent inverse-responder
  verification (`ALL` = 8 checks), cancellation, and ambiguous task ownership
  rejection.
