# Modbus ASCII Server (`modbus_ascii_server`)

Managed Modbus ASCII (`:` + hex + LRC + `\r\n` serial framing carried over TCP/PTY)
service role backed by unmodified `pymodbus 3.17.0` inside the shared
`protocol-target-lab/modbus:0.1.0` runtime image. See
[Modbus Shared Runtime](../../common/docs/modbus_common.md).

## Defaults

- `bind_ip`: `"0.0.0.0"`
- `port`: `5021` (`1..=65535`)
- `unit_id`: `1` (`1..=247`)
- `allow_write`: `false`
- `holding_register_seed`: `[100, 200, 300, 400]`
- `max_connections`: `32` (`1..=100`)
- `response_mode`: `"normal"`

## Host Local PTY Bridge Helper

For serial-only ASCII masters expecting a local TTY device path, run the installed helper
script on the test host as `root`:

```bash
sudo /usr/libexec/protocol-target-lab/modbus_ascii_serial.py start --host 127.0.0.1 --port 5021
sudo /usr/libexec/protocol-target-lab/modbus_ascii_serial.py status
sudo /usr/libexec/protocol-target-lab/modbus_ascii_serial.py stop
```

The helper exposes `/run/protocol-target-lab/serial/modbus-ascii` (group `dialout`, mode `0660`).
