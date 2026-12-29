# Modbus TCP Client (`modbus_tcp_client`)

Active finite-request Modbus TCP client role backed by unmodified `pymodbus 3.17.0`
inside the shared `protocol-target-lab/modbus:0.1.0` runtime image. See
[Modbus Shared Runtime](../../common/docs/modbus_common.md).

## Supported Operations

- `status`: read current run state, limits, and persisted `last_form`.
- `send`: submit a single or repeated (`count` `1..=100`, `interval_ms` `0..=5000`, `timeout_ms` `200..=15000`) Modbus TCP request.
- `stop`: cancel an active sending run without affecting other roles.

## Supported Function Codes

- `fc01_read_coils` (`quantity` `1..=125`)
- `fc02_read_discrete_inputs` (`quantity` `1..=125`)
- `fc03_read_holding_registers` (`quantity` `1..=125`)
- `fc04_read_input_registers` (`quantity` `1..=125`)
- `fc05_write_single_coil` (`write_value`: boolean)
- `fc06_write_single_register` (`write_value`: integer `0..=65535`)

## CLI Examples

```bash
plabctl describe modbus_tcp_client
plabctl invoke modbus_tcp_client --input request.json
```
