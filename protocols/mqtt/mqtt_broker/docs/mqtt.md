# MQTT Broker (`mqtt_broker`)

This role runs the real Eclipse Mosquitto 2.0.18 broker with the documented
`full-packet-size-v1` upstream backport. It provides anonymous MQTT 3.1.1 and
MQTT 5.0 over plain TCP for a controlled lab. TLS, websockets, password/SCRAM
authentication, bridges, and durable persistence are outside this role.

```json
{"bind_ip":"0.0.0.0","port":18883,"max_connections":32,"max_packet_size":1048576}
```

The host binding accepts an IPv4 unicast or wildcard address and port 1–65535.
Under host networking, Mosquitto binds directly to the configured `bind_ip` and
`port` over IPv4 TCP (`socket_domain ipv4`). It does not open an implicit 1883
listener. `max_connections` accepts integer 1–128 and `max_packet_size` integer
128–1048576, measured as the entire MQTT packet including its fixed header.
Unknown keys, nulls, fractional values, and booleans in integer fields are
rejected. These limits are enforced by Mosquitto, not a Python network proxy.
MQTT 5 CONNACK advertises its configured maximum packet size. The backport
counts command + actual Remaining Length encoding + body on incoming packets
and includes the command byte in outgoing client-advertised limits. Image
capability label `io.protocol-target-lab.mqtt-packet-size=full-v1` identifies
this behavior.

The service wrapper validates the JSON and passes an isolated generated
configuration to Mosquitto through an anonymous Linux memory file descriptor.
It reads no system broker configuration, writes no config or state file, and
execs the foreground broker as UID/GID 65532. Persistence is disabled, so
retained/session data does not survive a restart. Docker captures
connection/protocol logs with the manager's normal log rotation limits. The
generated configuration puts the explicit listener before listener-specific
options, avoiding an implicit default listener on 1883.

## Build and offline assets

```sh
make fetch-deps                        # online base + builder preparation
make verify-deps                       # verify local caches, base, and builder
make images ROLE=mqtt_broker           # network-disabled runtime build
make role-assets ROLE=mqtt_broker      # export v3 archive, sources, and manifest
```

The image is `protocol-target-lab/mqtt:0.1.1`. The fixed Python bookworm base,
Mosquitto source URL/hash, and flags are in
`protocols/mqtt/mqtt_broker/image/dependencies.lock.json` and
`protocols/mqtt/mqtt_broker/image/base-image.lock`. The broker is built from
the unchanged upstream archive with the explicit two-expression packet-size
backport in `protocols/mqtt/mqtt_broker/image/third-party/mosquitto/patches/`,
with TLS, cJSON, websockets, systemd, bridges, persistence, and control-topic
support disabled. The runtime has no additional installed broker library
packages. The compiler stays in `protocol-target-lab/mqtt-build:2.0.18`.

The runtime image embeds the complete unmodified Mosquitto source archive,
backport diff, upstream provenance, exact application script and hashes,
EPL/EDL texts, bundled uthash/utlist notices, and exact build recipes under
`/usr/share/doc/protocol-target-lab-mqtt/`. `make role-assets ROLE=mqtt_broker`
exports the v3 offline bundle alongside these materials and SHA-256 digests.
See `protocols/mqtt/mqtt_broker/image/third-party/mosquitto/README.md` for
notices and redistribution terms. Original Python wrapper/client code uses MIT;
upstream and base-image components retain their own licenses.

## Read-only delivery client

The same image contains `/opt/protocol-target-lab/client.py`. Its default
entrypoint remains the server; override it for a one-shot test or invoke
verification through `plabctl invoke mqtt_broker --input request.json`:

```sh
docker run --rm --network=host --entrypoint python3 protocol-target-lab/mqtt:0.1.1 \
  -u /opt/protocol-target-lab/client.py --host 127.0.0.1 --port 18883 \
  --method ALL --path plab/test \
  --config-json '{"bind_ip":"0.0.0.0","port":18883,"max_connections":32,"max_packet_size":1048576}'
```

`--method` accepts `MQTT311_QOS0`, `MQTT311_QOS1`, `MQTT311_QOS2`,
`MQTT5_QOS0`, `MQTT5_QOS1`, `MQTT5_QOS2`, or `ALL`. Each selected scenario runs
twice. `--path` is the fixed test prefix `plab/test`; the client appends a new
random suffix and uses separate random publisher/subscriber IDs for each run.
It never changes broker settings or starts a server.

Each check connects an independent subscriber, verifies its granted SUBACK,
then connects a publisher and sends a random payload. It verifies the actual
subscriber topic, payload, and QoS. QoS 1 completes PUBACK handling on both
sides; QoS 2 completes PUBLISH/PUBREC/PUBREL/PUBCOMP on both sides. A publisher
acknowledgement alone cannot pass the check. MQTT 5 property lengths and
acknowledgement reason codes are parsed and checked. All generated packets fit
within the minimum configured 128-byte maximum. The service can validly allow
one connection, but the independent delivery test requires two: with
`max_connections=1` it fails clearly before making any network request.

stdout is a single JSON report with `passed`, per-scenario `checks`, `summary`,
and elapsed `seconds`; pass exits 0 and failure exits 1. Each check includes
protocol/QoS/topic, bounded payload and packet previews, original lengths and
SHA-256, and a trace of real packet types in both directions. Each socket has
a three-second timeout, the whole run a 30-second deadline, incoming packets
are bounded by the applied limit and a 1 MiB hard ceiling, and the report is
capped at 512 KiB.

Focused standard-library parser, config, and patch tests run with:

```sh
python3 -B -m unittest discover -s protocols/mqtt/mqtt_broker/worker -p 'test_*.py'
```
