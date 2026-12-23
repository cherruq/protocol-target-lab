# MQTT-SN Gateway (`mqtt_sn_gateway`)

This role runs the real Eclipse Paho MQTT-SN UDP gateway 1.5.1, pinned to
commit `e1e1b733e0fecef6bed92798d7f6d6440d9026f2`, together with a private
loopback Mosquitto 2.0.18/full-v1 broker supervised inside one container.
It is completely independent of any other role workspace. The gateway runs in
transparent mode; the included verification client proves MQTT-SN QoS 1
end-to-end delivery to an independent MQTT 3.1.1 subscriber on the private
broker and verifies native multicast `GWINFO` discovery. This role does not
claim QoS 0/QoS 2 client acceptance, DTLS, serial sensor networks, forwarding,
aggregation, authentication, or persistence.

```json
{"bind_ip":"0.0.0.0","port":1884,"discovery_group":"239.192.0.2","discovery_port":1885,"gateway_id":1,"broker_host":"127.0.0.1","broker_port":28897,"predefined_topics":[{"topic_id":1,"topic":"plab/predefined"}]}
```

## Configuration and host-network boundaries

The Paho UDP implementation binds all IPv4 interfaces, so `bind_ip` is fixed to
`0.0.0.0` and `broker_host` is fixed to `127.0.0.1`. The container uses
`--network host` and `--ipc private` with a private PID namespace to preserve
native multicast discovery while keeping working files, native ring-buffer key
files, and IPC isolated inside the container.

- `port` (default `1884`) and `discovery_port` (default `1885`) must be distinct
  integers in `1`–`65535`.
- `discovery_group` (default `239.192.0.2`) must be an IPv4 multicast address
  (`224.0.0.0`–`239.255.255.255`).
- `gateway_id` (default `1`) must be an integer in `1`–`255`.
- `broker_port` (default `28897`) must be an integer in `1`–`65535` and binds
  strictly to `127.0.0.1` TCP (never implicitly port `1883`).
- `predefined_topics` contains `1`–`16` global `*` mappings with unique
  `topic_id` values in `1`–`65534` and unique `topic` names (`1`–`128` visible
  ASCII bytes `0x21`–`0x7e`, excluding whitespace, `,`, `+`, `#`, leading `$`,
  and reserved `plab/test` or `plab/test/...`). Unknown/null fields and invalid
  types are rejected.

## Native capacity guard and supervision

A documented original project native patch (`register-capacity-bounded-v1`)
protects per-client `REGISTER` table exhaustion (50 entries): when the table is
full, the native handler preserves existing mappings and sends a native `REGACK`
with `TopicId=0`, the request `MsgId`, and congestion return code `0x01` instead
of dereferencing `nullptr`. This is an original project correction, not an
upstream backport.

The non-root PID 1 (`65532:65532`) supervises and reaps both native children.
Any unexpected exit of either `mosquitto` or `MQTT-SNGateway` terminates its
peer and fails the worker. `SIGTERM` is translated to `SIGINT` for Paho and
`SIGTERM` for Mosquitto with bounded teardown. Native stdout/stderr is forwarded
as bounded JSON lines with Docker log rotation.

The native fixed client-object pool is `64` (not a concurrent connection limit,
as disconnected identities may retain table slots). The verification client
reuses two equal-length reserved identities, `plab-sn-normal` and
`plab-sn-predef`; avoid reusing those identities or their short prefixes for
external manual clients.

## Role operations and CLI calls

Use `plabctl describe mqtt_sn_gateway` and `plabctl schema mqtt_sn_gateway` to
inspect the role contract, or invoke operations with
`plabctl invoke mqtt_sn_gateway --input request.json`:

```json
{"operation":"configure","input":{"port":1884,"discovery_port":1885,"gateway_id":1,"broker_port":28897}}
```

```json
{"operation":"start","input":null}
```

```json
{"operation":"verification.start","input":{"method":"ALL","path":"plab/test"}}
```

## Build, offline assets, and verification

```sh
make fetch-deps
make verify-deps
make images ROLE=mqtt_sn_gateway
make role-assets ROLE=mqtt_sn_gateway
```

The runtime image is `protocol-target-lab/mqtt-sn:0.1.1` (`PLAB_MQTTSN_IMAGE`).
`make fetch-deps` pulls the locked `python:3.12-slim-bookworm` base digest and
prepares the declared builder image `protocol-target-lab/mqtt-sn-build:1.5.1`
from `protocols/mqtt_sn/mqtt_sn_gateway/image/build.Dockerfile`;
`make verify-deps` verifies both the base image and builder image are locally
present before offline builds. The offline multi-stage Dockerfile then compiles
both Paho MQTT-SN Gateway 1.5.1 and private Mosquitto 2.0.18/full-v1 under
`--network=none` from the SHA-256 verified archives and patches under
`protocols/mqtt_sn/mqtt_sn_gateway/image/third-party/`, embedding full
corresponding sources, notices, and build recipes under
`/usr/share/doc/protocol-target-lab-mqtt-sn/`.

The same-image verification client (`client.py`) supports methods `CONNECT`,
`REGISTER_PUBLISH`, `PREDEFINED_PUBLISH`, `DISCOVERY`, and `ALL` (each run
twice; `ALL` executes 8 checks) on path `plab/test`, with a 3-second per-phase
timeout, 30-second overall deadline, and 512 KiB report limit.

```sh
python3 -B -m unittest discover -s protocols/mqtt_sn/mqtt_sn_gateway/worker -p 'test_*.py'
```
