# PROFINET DCP/PTCP Target (`profinet_target`)

One owned container runs three concurrent Ethernet Layer-2 identities: a newly compiled `p-net 0.2.0` DCP native process (`pn_native`), and two independent software PTCP nodes (`ptcp_n` without FollowUp `0xFF43` and `ptcp_f` with FollowUp `0xFF41+0xFF42`). Their actual data MAC addresses are distinct. The managed source uses a read-only root filesystem and a private 2 MiB `/run/protocol-target-lab` tmpfs; only the native store volume (`/var/lib/protocol-target-lab/profinet-native`) is persistently writable. The management interface and unpublished read-only observer (TCP `18087`) are isolated from the data interface (`pn0`) and two private macvlan children (`pnptcpn`, `pnptcpf`). The source requires `NET_RAW` and `NET_ADMIN` inside its private network namespace; one-shot verification peers require only `NET_RAW`. No host interface, route, clock, or existing protocol service is configured by the worker.

This is a finite software laboratory profile. It does not provide cyclic PLC I/O, IRT, a hardware clock, physical LED/GPIO, media transport, or PI certification. Upstream `p-net` PTCP is a stub; PTCP behavior here is explicitly software. Native `p-net` may also open its internal UDP `34964` and LLDP facilities; their complete functionality is outside this profile.

## Configuration

The six required top-level configuration fields are `wire_profile`, `link`, `test_peer_mac`, `dcp`, `ptcp_n`, and `ptcp_f`. See `plabctl schema profinet_target` and `protocols/profinet/profinet_target/worker/runtime-contract.json`.

- All four configured MACs (`test_peer_mac`, `dcp.mac`, `ptcp_n.mac`, `ptcp_f.mac`) must be nonzero unicast, canonicalized to lowercase, and mutually distinct.
- `link` is fixed to `{"mode": "owned-data-l2"}`, creating two owned internal Docker bridges (`management` and `data`, with `group_fwd_mask=0x4000` on `data` so link-local multicast `01:80:c2:00:00:0e` forwards cleanly) and one persistent Docker volume tracked by a trusted recovery receipt under `<PLAB_DATA_DIR>/profinet/<instance>.json`.
- `dcp.initial_station_name` and `dcp.initial_ip_suite` initialize a **new** native store only. Existing native values survive source replacement, manager restart, package upgrade, and reinstallation. Editing an initializer does not send a DCP Set or wipe the native store.
- Station initializers use lowercase DNS-style labels (1..240 ASCII bytes, each label 1..63 bytes, no leading/trailing hyphens or empty labels), rejecting four numeric labels and reserved first labels `port-NNN` / `port-NNN-NNNNN`.
- An unconfigured IP suite is exactly `0.0.0.0 / 0.0.0.0 / 0.0.0.0`. Otherwise contiguous mask, nonzero non-loopback unicast host, and no network/broadcast host are required (`/31` and `/32` have no valid native host). Gateway must be `0.0.0.0` or a same-subnet unicast host, and the data subnet must not overlap the management network.
- `ptcp_n.scenario.mode` supports `good`, `wrong-seq`, `bad-tlv`, `wrong-port`, and `old-seq-first`.
- `ptcp_f.scenario.mode` additionally supports `missing-follow-up`, `truncated-follow-up`, `follow-up-reserved`, `follow-up-padding`, `follow-up-duplicate-port`, and `follow-up-bad-end`. `ptcp_f.truncated_follow_up_size` (`16..45`) is always required, validated, and included in the configuration fingerprint even when inactive.

## CLI Operations

```bash
plabctl describe profinet_target
plabctl schema profinet_target
printf '%s\n' '{"operation":"status","input":null}' | plabctl invoke profinet_target --input -
printf '%s\n' '{"operation":"start","input":null}' | plabctl invoke profinet_target --input -
printf '%s\n' '{"operation":"runtime","input":null}' | plabctl invoke profinet_target --input -
printf '%s\n' '{"operation":"connection","input":null}' | plabctl invoke profinet_target --input -
printf '%s\n' '{"operation":"verification.start","input":{"method":"ALL","path":"suite"}}' | plabctl invoke profinet_target --input -
printf '%s\n' '{"operation":"verification.status","input":null}' | plabctl invoke profinet_target --input -
printf '%s\n' '{"operation":"stop","input":null}' | plabctl invoke profinet_target --input -
```

## Verification Suite

The built-in disposable same-image peer joins both exact networks (`management` and `data`, with `test_peer_mac` on `data`) and verifies the currently applied configuration snapshot within a 90-second client budget (100-second manager execution limit):

- `ALL` (read-only, 24 checks / 26 request frames): 7 native DCP reads ×2 (`IdentifyAll`, `IdentifyCurrentName`, `GetStationName`, `GetIPv4`, `GetDeviceID`, `GetDeviceRole`, `GetDeviceOptions`), `PTCP_N_DELAY` ×2, `PTCP_F_DELAY` ×2, `PTCP_SYNC` ×2, `PTCP_SYNC_FOLLOW_UP` ×2, and `PTCP_ANNOUNCE` ×2. Under `good`, this yields 26 actual response frames (20 selected matches + 6 legitimate responses from the other Delay node). Sync/Announce have no wire ACK and are verified via fresh request hashes and accepted events on both PTCP nodes.
- Individual read-only cases: `DCP_READ`, `PTCP_N_DELAY`, `PTCP_F_DELAY`, `PTCP_SYNC`, `PTCP_SYNC_FOLLOW_UP`, `PTCP_ANNOUNCE`.
- Opt-in write/signal cases (never included in `ALL`):
  - `DCP_WRITE_STATION_TEMP` and `DCP_WRITE_IP_TEMP`: single temporary DCP Set + wire verify + qualified restore (reserving 30 seconds for restoration). Require a stable, AR-free, OS-consistent, save-validated baseline and confirm `restoration_complete=true`.
  - `DCP_SIGNAL`: verifies two rounds of 3×1 Hz software LED callback transitions (`True, False, True, False, True, False`), distinct from any physical LED.

## Runtime Observation & External Tools

The private observer binds only the management IPv4 at TCP `18087` and serves read-only `GET /v1/status` and `GET /v1/events?after=CURSOR&limit=1..16` (1-second deadline, 8 concurrent slots, 8 KiB request header cap, 64 KiB response cap, 256-event ring).

Runtime snapshots cross-check PID 1, native child `pn_native` PID/start ticks/ELF SHA-256 against the immutable rootfs digest, private UDP `34964`, all four interfaces (`management`, `pn0`, `pnptcpn`, `pnptcpf`), host-side `data` veth master binding, native store marker, and exclusive writer `flock`. Native current memory, nonvolatile memory, on-disk ABI validation, and actual OS data-interface application are reported separately so DCP ACK is never confused with OS apply success.

External tools may join the owned `data` network directly with their own unicast MAC (see `connection` output for the exact network ID and host-veth template). While an external endpoint remains attached, stopping the source retains the `data` network rather than detaching foreign containers.

## Offline Build & Delivery

```bash
python3 -B scripts/roles.py build-builders profinet_target
make verify-deps
make images ROLE=profinet_target
make role-assets ROLE=profinet_target
```

Complete upstream archives (`p-net 0.2.0` commit `3e650720850e1f31f8a419c8aa135a2e81b44ddb`, `osal` commit `88784fcfff7a1b74e20bdeb71a55c2cdd22b4a59`, `cmake-tools` commit `45c751c60d75bbad5eb327624c259cc02b6564b2`), full GPL-3.0 / BSD-3-Clause notices, the thin native C application, and offline build recipes are stored under `protocols/profinet/profinet_target/image/` and embedded under `/usr/share/doc/protocol-target-lab-profinet/` inside the runtime image.
