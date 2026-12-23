# MQTT Broker acceptance (`mqtt_broker`)

The `mqtt_broker` role runs native Eclipse Mosquitto 2.0.18 with the two
documented upstream packet-size backports (`full-packet-size-v1`) in an
isolated host-networked container. It exposes anonymous MQTT 3.1.1 and 5.0 over
plain IPv4 TCP with QoS 0/1/2. TLS, authentication, websockets, and durable
sessions are outside this role.

## Packet-size backport and verification

Independent raw-wire tests on unmodified Mosquitto 2.0.18 showed that incoming
packet size checks omitted Remaining Length bytes and outgoing MQTT 5 client
limits omitted the command byte, allowing packets larger than the configured or
advertised maximum.

The bundled backport applies the two corresponding upstream expressions with
verified original, patch, and result SHA-256 hashes (see
`protocols/mqtt/mqtt_broker/image/third-party/mosquitto/patches/README.md`).
Both image preparation and container resource matching require the full set of
`io.protocol-target-lab.*` capability labels including
`mqtt-packet-size=full-v1` and `mosquitto-patches=full-packet-size-v1`.

## Functional and lifecycle coverage

- Six version/QoS cases (`MQTT311_QOS0`..`MQTT5_QOS2`) and `ALL` use
  independent subscriber and publisher client IDs and unique `plab/test/<nonce>`
  topics. The subscriber receives the exact payload and both sides complete all
  QoS acknowledgements; each case runs twice (`ALL` produces 12 checks).
- Connection and packet limits are validated across Rust, TypeScript, and
  Python workers and enforced by Mosquitto. A `max_connections=2`,
  `max_packet_size=128` broker passes repeated `ALL` runs. A
  `max_connections=1` broker is valid for service startup, while the
  independent two-client test is rejected clearly before container launch.
- Host-network preflight checks host IP bindability, `/proc/net/tcp{,6}`
  listener inodes, and private `PidMode` owned-container socket inodes before
  start or restart.
- Startup readiness checks verify container liveness and identity first, then
  perform a real MQTT 3.1.1 `CONNECT`/`CONNACK`, `PING`/`PINGRESP`, and
  `DISCONNECT` handshake and wait for EOF so readiness does not hold a slot.
- Saved configuration drafts remain separate from the applied runtime snapshot
  until an explicit start or restart operation succeeds.

## Delivery boundary

The runtime image `protocol-target-lab/mqtt:0.1.1` builds offline
(`--network=none --pull=false`) from `protocol-target-lab/mqtt-build:2.0.18`
and the pinned Debian Python base. The image and `make role-assets ROLE=mqtt_broker`
export include the unmodified Mosquitto archive, backport diff and apply
script, license texts, and exact build recipes.
