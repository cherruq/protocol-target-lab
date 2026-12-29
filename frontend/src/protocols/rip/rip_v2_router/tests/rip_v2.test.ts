import assert from "node:assert/strict";
import test from "node:test";
import {
  DEFAULT_RIP_AUTH_PASSWORD,
  isRipConfig,
  normalizeAuthModeChange,
  redactRipConfigForExport,
  ripDescription,
  validateRipConfig,
  type RipConfig,
  type RipSpec,
} from "../../common/rip-config.ts";
import { currentRipRuntime, ripLocalReady } from "../../common/rip-runtime.ts";

const V2_SPEC: RipSpec = {
  roleId: "rip_v2_router",
  displayName: "RIPv2 Router",
  ripVersion: 2,
  supportsAuth: true,
  rfcLabel: "RFC 2453 RIPv2",
  modeLabel: "mode multicast (224.0.0.9)",
  observerPort: 18093,
  path: "rip-v2",
  configGuideId: "rip_v2_router.configuration",
  verificationGuideId: "rip_v2_router.verification",
};

const VALID_V2: RipConfig = {
  subnet_cidr: "10.240.52.0/24",
  router_ip: "10.240.52.2",
  peer_ip: "10.240.52.3",
  router_id: "10.240.52.2",
  update_time: 5,
  timeout_time: 30,
  advertised_routes: ["192.168.201.0/24", "10.99.1.0/26"],
  auth_mode: "plaintext",
  auth_password: "SecretRip2!",
};

test("RIPv2 config validates VLSM, auth password safety, non-canonical CIDR, and redacts secrets", () => {
  assert.equal(isRipConfig(V2_SPEC, VALID_V2), true);
  assert.doesNotThrow(() => validateRipConfig(V2_SPEC, VALID_V2));
  for (const invalid of [
    { ...VALID_V2, auth_password: "bad;semi" },
    { ...VALID_V2, auth_password: 'bad"quote' },
    { ...VALID_V2, advertised_routes: ["10.99.1.0/31"] },
    { ...VALID_V2, subnet_cidr: "10.240.52.0/024" },
    { ...VALID_V2, subnet_cidr: "10.240.52.0/+24" },
    { ...VALID_V2, advertised_routes: ["10.99.1.0/026"] },
  ]) {
    assert.throws(() => validateRipConfig(V2_SPEC, invalid), Error);
  }

  // Switching auth_mode to none restores valid password so disabled input never traps submission.
  const emptyDraft: RipConfig = { ...VALID_V2, auth_password: "" };
  assert.throws(() => validateRipConfig(V2_SPEC, emptyDraft), Error);
  const restoredSaved = normalizeAuthModeChange(emptyDraft, "none", "SavedPwd1");
  assert.equal(restoredSaved.auth_mode, "none");
  assert.equal(restoredSaved.auth_password, "SavedPwd1");
  assert.doesNotThrow(() => validateRipConfig(V2_SPEC, restoredSaved));
  const restoredDefault = normalizeAuthModeChange(emptyDraft, "none", "");
  assert.equal(restoredDefault.auth_password, DEFAULT_RIP_AUTH_PASSWORD);
  assert.doesNotThrow(() => validateRipConfig(V2_SPEC, restoredDefault));

  const desc = ripDescription(V2_SPEC, VALID_V2);
  assert.ok(!desc.includes("SecretRip2!"));
  assert.ok(desc.includes("口令已隐藏"));

  const exported = redactRipConfigForExport(VALID_V2);
  assert.equal(exported.auth_password, "[REDACTED]");
});

test("RIPv2 runtime unwrapping enforces version=2", () => {
  const runtime = {
    schema_version: 1,
    protocol: "rip" as const,
    rip_version: 2 as const,
    boot_id: "boot-2",
    runtime_id: "rt-2",
    config_sha256: "def",
    worker_ready_after_bind: true,
    event_loop_age_ms: 80,
    bird: {
      ready: true,
      running: true,
      pid: 99,
      version: "2.20.1",
      rip_version: 2 as const,
      router_id: "10.240.52.2",
      subnet_cidr: "10.240.52.0/24",
      router_ip: "10.240.52.2",
      peer_ip: "10.240.52.3",
      gateway_ip: "10.240.52.1",
      update_time: 5,
      timeout_time: 30,
      advertised_routes: ["192.168.201.0/24", "10.99.1.0/26"],
      auth_mode: "plaintext",
      routes: [],
      neighbors: [],
    },
    interfaces: { management: null, data: null },
    counters: {
      tx_request: 0,
      tx_response: 2,
      rx_request: 1,
      rx_response: 1,
      malformed: 0,
    },
    last_packet: null,
    recent_events: [],
  };

  const unwrapped = currentRipRuntime(
    2,
    { available: true, source_container_id: "cid-2", runtime },
    "cid-2",
  );
  assert.ok(unwrapped);
  assert.equal(ripLocalReady(unwrapped, 150), true);
  assert.equal(
    currentRipRuntime(
      1,
      { available: true, source_container_id: "cid-2", runtime },
      "cid-2",
    ),
    null,
  );
});
