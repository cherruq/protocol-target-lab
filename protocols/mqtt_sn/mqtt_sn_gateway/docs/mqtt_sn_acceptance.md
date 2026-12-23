# MQTT-SN Gateway acceptance (`mqtt_sn_gateway`)

Role `mqtt_sn_gateway` provides Web/CLI configuration, lifecycle management,
bounded logs, live multicast discovery and private-broker readiness probing,
restart adoption, and same-image disposable client verification for Eclipse Paho
MQTT-SN Gateway 1.5.1 (with the `register-capacity-bounded-v1` guard) and a
private loopback Mosquitto 2.0.18/full-v1 broker.

## Protocol and resource coverage

- Independent UDP wire client checks verify `CONNECT` (CleanSession handshake
  and `DISCONNECT`), `REGISTER_PUBLISH` (dynamic `plab/test/<nonce>` topic
  registration, QoS 1 `PUBLISH`/`PUBACK`, and independent MQTT 3.1.1 subscriber
  payload proof on the private broker), `PREDEFINED_PUBLISH` (end-to-end QoS 1
  delivery proof for every configured predefined topic), and `DISCOVERY`
  (multicast `SEARCHGW`/`GWINFO` matching `gateway_id`, source port, and
  configured multicast group). Each selected case runs twice (`ALL` = 8 checks).
- Per-client registration table exhaustion returns native `REGACK` with
  `TopicId=0`, original `MsgId`, and congestion return code `0x01` on the 51st
  distinct `REGISTER`, preserving existing mappings and active sessions.
- Configuration enforces fixed `0.0.0.0` gateway UDP and `127.0.0.1` private TCP
  broker bindings, distinct UDP ports, valid IPv4 multicast `discovery_group`,
  `gateway_id` `1`–`255`, and `1`–`16` unique visible-ASCII predefined topics
  excluding whitespace, `,`, `+`, `#`, leading `$`, and `plab/test`.

## Management, preflight, and isolation

- Preflight checks all three endpoints (exclusive gateway UDP, shared multicast
  discovery UDP, and loopback-only private broker TCP) plus multicast route and
  group membership before replacing a running container. On restart, the manager
  inspects socket inodes inside the worker's private PID namespace (verifying
  container identity before and after) so foreign shared listeners still block
  promoting a port to exclusive use.
- Container adoption requires `--network host`, `--ipc private`, a private PID
  namespace, matching config fingerprint, and all five required image capability
  labels (`mqtt-sn-response-schema=1`, `mqtt-sn-client-schema=1`,
  `mqtt-sn-register-capacity=bounded-v1`, `paho-mqtt-sn-version=1.5.1`,
  `mqtt-sn-broker-packet-size=full-v1`).
- Only `mqtt_sn_gateway` is published in the role catalog; legacy hyphenated IDs
  return `404` / `invalid_arguments`.

## Delivery boundary

- The runtime image `protocol-target-lab/mqtt-sn:0.1.1` builds offline with
  `make images ROLE=mqtt_sn_gateway` from the locked `python:3.12-slim-bookworm`
  digest, prepared compiler image `protocol-target-lab/mqtt-sn-build:1.5.1`, and
  pinned third-party sources under
  `protocols/mqtt_sn/mqtt_sn_gateway/image/third-party/`.
- Exported v3 role assets (`make role-assets ROLE=mqtt_sn_gateway`) include the
  image archive, worker sources, unit tests, acceptance cases, docs, build
  recipes, pinned Paho and Mosquitto archives, patches, and full license notices.
- The manager binary's Rust/Web license bundle (`THIRD_PARTY_LICENSES.txt` /
  `third-party/licenses.json`) describes its own closure separately from the
  worker image.
