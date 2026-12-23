# IGMP Member Acceptance Notes

## Scope and evidence boundaries

- `igmp_member` holds real Linux kernel IPv4 multicast memberships (`IP_ADD_MEMBERSHIP`) on the shared host kernel; container network namespaces isolate interfaces and routing tables but do not provide a separate guest kernel.
- The worker never crafts raw IGMP Reports or synthetic acknowledgements. All verified Reports are emitted by the Linux kernel and matched by canonical IPv4 SHA-256 (excluding Ethernet frame padding) across both the source container's AF_PACKET observer and the separate peer interface.
- Software bridge (`docker-bridge`), host Ethernet (`host-interface`), and owned kernel VXLAN (`owned-vxlan`) evidence layers are distinct; a passing `docker-bridge` verification does not establish physical LAN or cross-node reachability.

## Build and verification commands

- Worker unit tests (including `test_igmp.py` and `test_igmp_link.py`):
  `python3 -B scripts/roles.py test`
- Offline runtime image build:
  `make images ROLE=igmp_member`
- Role asset export:
  `make role-assets ROLE=igmp_member ASSET_DIR=dist/igmp-assets`
- Full repository checks:
  `make check-roles && make verify-deps && make test`

## Security and cleanup invariants

- Service and verification containers run with `Privileged=false`, `IpcMode=private`, private `PidMode`, `CapDrop=ALL`, `CapAdd=["NET_RAW"]`, no mounts/devices/port bindings, and per-container 32-hex `PLAB_RUNTIME_ID`.
- Container inspection and cleanup always use full `--no-trunc` container IDs and verify exact deployment/instance/role ownership labels before removal.
- Explicit `stop` and `plabctl stop-all` remove owned containers first, then clean up empty ownership-verified Docker bridge networks and owned VXLAN receipts without touching foreign endpoints or host interfaces.
