# Modbus RTU Server (`modbus_rtu_server`)

Managed Modbus RTU (CRC-16 serial framing carried over TCP/PTY) service role backed by
unmodified `pymodbus 3.17.0` inside the shared `protocol-target-lab/modbus:0.1.0` runtime
image. See [Modbus Shared Runtime](../../common/docs/modbus_common.md).

## Defaults

- `bind_ip`: `"0.0.0.0"`
- `port`: `5020` (`1..=65535`)
- `unit_id`: `1` (`1..=247`)
- `allow_write`: `false`
- `holding_register_seed`: `[100, 200, 300, 400]`
- `max_connections`: `32` (`1..=100`)
- `response_mode`: `"normal"`

## Host Local PTY Bridge Helper

For serial-only RTU masters expecting a local TTY device path, run the installed helper
script on the test host as `root`:

```bash
sudo /usr/libexec/protocol-target-lab/modbus_rtu_serial.py start --host 127.0.0.1 --port 5020
sudo /usr/libexec/protocol-target-lab/modbus_rtu_serial.py status
sudo /usr/libexec/protocol-target-lab/modbus_rtu_serial.py stop
```

The helper exposes `/run/protocol-target-lab/serial/modbus-rtu` (group `dialout`, mode `0660`).
