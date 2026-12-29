import assert from "node:assert/strict";
import test from "node:test";
import {
  isRipConfig,
  ripDescription,
  sameRipConfig,
  validateRipConfig,
  type RipConfig,
  type RipSpec,
} from "../../common/rip-config.ts";
import { currentRipRuntime, ripLocalReady } from "../../common/rip-runtime.ts";

const V1_SPEC: RipSpec = {
  roleId: "rip_v1_router",
  displayName: "RIPv1 Router",
  ripVersion: 1,
  supportsAuth: false,
  rfcLabel: "RFC 1058 RIPv1",
  modeLabel: "mode broadcast",
  observerPort: 18092,
  path: "rip-v1",
  configGuideId: "rip_v1_router.configuration",
  verificationGuideId: "rip_v1_router.verification",
};

const VALID_V1: RipConfig = {
  subnet_cidr: "10.240.51.0/24",
  router_ip: "10.240.51.2",
  peer_ip: "10.240.51.3",
  router_id: "10.240.51.2",
  update_time: 5,
  timeout_time: 30,
  advertised_routes: ["192.168.101.0/24", "192.168.102.0/24"],
};

test("RIPv1 config validates classful prefixes and rejects VLSM, non-canonical CIDR, or auth fields", () => {
  assert.equal(isRipConfig(V1_SPEC, VALID_V1), true);
  assert.equal(isRipConfig(V1_SPEC, { ...VALID_V1, auth_mode: "none" }), false);
  assert.doesNotThrow(() => validateRipConfig(V1_SPEC, VALID_V1));
  assert.doesNotThrow(() =>
    validateRipConfig(V1_SPEC, {
      ...VALID_V1,
      advertised_routes: ["172.30.0.0/16", "192.168.101.0/24"],
    }),
  );
  for (const invalid of [
    { ...VALID_V1, advertised_routes: ["10.99.1.0/26"] },
    { ...VALID_V1, subnet_cidr: "10.240.51.0/024" },
    { ...VALID_V1, subnet_cidr: "10.240.51.0/+24" },
    { ...VALID_V1, advertised_routes: ["192.168.101.0/024"] },
    { ...VALID_V1, router_ip: "10.240.51.1" },
    { ...VALID_V1, peer_ip: "10.240.51.2" },
    { ...VALID_V1, update_time: 10, timeout_time: 20 },
  ]) {
    assert.throws(() => validateRipConfig(V1_SPEC, invalid), Error);
  }
  assert.equal(sameRipConfig(V1_SPEC, VALID_V1, { ...VALID_V1 }), true);
  assert.ok(ripDescription(V1_SPEC, VALID_V1).includes("192.168.101.0/24"));
});

test("RIPv1 runtime unwrapping enforces version=1 and source_container_id match", () => {
  const runtime = {
    schema_version: 1,
    protocol: "rip" as const,
    rip_version: 1 as const,
    boot_id: "boot-1",
    runtime_id: "rt-1",
    config_sha256: "abc",
    worker_ready_after_bind: true,
    event_loop_age_ms: 100,
    bird: {
      ready: true,
      running: true,
      pid: 42,
      version: "2.20.1",
      rip_version: 1 as const,
      router_id: "10.240.51.2",
      subnet_cidr: "10.240.51.0/24",
      router_ip: "10.240.51.2",
      peer_ip: "10.240.51.3",
      gateway_ip: "10.240.51.1",
      update_time: 5,
      timeout_time: 30,
      advertised_routes: ["192.168.101.0/24"],
      routes: [],
      neighbors: [],
    },
    interfaces: { management: null, data: null },
    counters: {
      tx_request: 0,
      tx_response: 1,
      rx_request: 0,
      rx_response: 0,
      malformed: 0,
    },
    last_packet: null,
    recent_events: [],
  };

  const unwrapped = currentRipRuntime(
    1,
    { available: true, source_container_id: "cid-1", runtime },
    "cid-1",
  );
  assert.ok(unwrapped);
  assert.equal(ripLocalReady(unwrapped, 200), true);
  assert.equal(ripLocalReady(unwrapped, 2500), false);
  assert.equal(
    currentRipRuntime(
      1,
      { available: true, source_container_id: "cid-other", runtime },
      "cid-1",
    ),
    null,
  );
  assert.equal(
    currentRipRuntime(
      2,
      { available: true, source_container_id: "cid-1", runtime },
      "cid-1",
    ),
    null,
  );
});
