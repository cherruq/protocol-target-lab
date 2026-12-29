# Modbus RTU over TCP Server (`modbus_rtu_over_tcp_server`)

Managed Modbus RTU over raw TCP (RTU + CRC-16 framing without MBAP header) service role
backed by unmodified `pymodbus 3.17.0` inside the shared `protocol-target-lab/modbus:0.1.0`
runtime image. See [Modbus Shared Runtime](../../common/docs/modbus_common.md).

## Defaults

- `bind_ip`: `"0.0.0.0"`
- `port`: `502` (standard port; grants minimal `NET_BIND_SERVICE` when `< 1024`)
- `unit_id`: `1` (`1..=247`)
- `allow_write`: `false`
- `holding_register_seed`: `[100, 200, 300, 400]`
- `max_connections`: `32` (`1..=100`)
- `response_mode`: `"normal"` (`"normal" | "illegal_function" | "slave_busy"`)

## CLI Examples

```bash
plabctl describe modbus_rtu_over_tcp_server
plabctl invoke modbus_rtu_over_tcp_server --input request.json
plabctl logs modbus_rtu_over_tcp_server --follow
```
