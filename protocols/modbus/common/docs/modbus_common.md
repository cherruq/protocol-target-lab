# Modbus Shared Runtime (`pymodbus 3.17.0`)

All five Modbus roles share a single offline container image (`protocol-target-lab/modbus:0.1.0`,
environment override `PLAB_MODBUS_IMAGE`) built from `protocols/modbus/common/image/Dockerfile`
using the unmodified hash-locked pure-Python `pymodbus 3.17.0` wheel (BSD-3-Clause).

## Shared Server Data Model

Every Modbus server role (`modbus_tcp_server`, `modbus_rtu_over_tcp_server`, `modbus_rtu_server`,
`modbus_ascii_server`) exposes four bounded in-memory register/bit banks on the configured
`unit_id` (`1..=247`):

| Bank | Function Codes | Addresses | Seed / Behavior |
| --- | --- | --- | --- |
| Coils | FC01 (read), FC05/FC15 (write) | `0..15` | Deterministic alternating bit pattern (`[1,0,1,0,1,0,1,0,0...]`); writes require `allow_write=true` |
| Discrete Inputs | FC02 (read) | `0..15` | Read-only deterministic pattern (`[1,1,0,0,1,0,1,0,0...]`) |
| Holding Registers | FC03 (read), FC06/FC16 (write) | `0..len(seed)-1` | Seeded from `holding_register_seed` (1–16 `u16` values, default `[100, 200, 300, 400]`); writes require `allow_write=true` |
| Input Registers | FC04 (read) | `0..3` | Read-only deterministic registers `[1001, 1002, 1003, 1004]` |

- Out-of-range addresses (for example register `500`) return Modbus exception `0x02` (`Illegal Data Address`).
- When `allow_write=false`, write requests (FC05/FC06/FC15/FC16) return Modbus exception `0x01` (`Illegal Function`).
- `response_mode`:
  - `normal`: normal read/write behavior according to `allow_write`.
  - `illegal_function`: valid-address requests return Modbus exception `0x01` (`Illegal Function`).
  - `slave_busy`: valid-address requests return Modbus exception `0x06` (`Slave Device Busy`).
- `max_connections`: bounded to `1..=100` (enforced natively by `pymodbus 3.17.0`).
- Memory-only state resets cleanly on every container restart.

## Security Boundaries

- Privileged ports (`< 1024`, including standard Modbus TCP port `502`) run with `--user 0:0 --cap-drop ALL --cap-add NET_BIND_SERVICE --ipc private` (never `--privileged`).
- Non-privileged ports (`>= 1024`) and active client containers run unprivileged as `--user 65532:65532 --cap-drop ALL --ipc private`.
