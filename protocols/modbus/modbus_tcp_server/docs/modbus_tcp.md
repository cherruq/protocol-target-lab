# Modbus TCP Server (`modbus_tcp_server`)

Managed Modbus TCP (MBAP framing) service role backed by unmodified `pymodbus 3.17.0`
inside the shared `protocol-target-lab/modbus:0.1.0` runtime image. See
[Modbus Shared Runtime](../../common/docs/modbus_common.md) for the shared register map,
fault modes, and security model.

## Defaults

- `bind_ip`: `"0.0.0.0"`
- `port`: `502` (standard Modbus TCP port; grants minimal `NET_BIND_SERVICE` when `< 1024`)
- `unit_id`: `1` (`1..=247`)
- `allow_write`: `false`
- `holding_register_seed`: `[100, 200, 300, 400]` (1–16 `u16` values)
- `max_connections`: `32` (`1..=100`)
- `response_mode`: `"normal"` (`"normal" | "illegal_function" | "slave_busy"`)

## CLI Examples

```bash
plabctl describe modbus_tcp_server
plabctl invoke modbus_tcp_server --input request.json
plabctl logs modbus_tcp_server --follow
```
