import test from "node:test";
import assert from "node:assert/strict";
import type { RuntimeEnvelope } from "../../../../shared/runtime-status.ts";
import {
  isLldpConfig,
  lldpDefaults,
  lldpDescription,
  sameLldpConfig,
  validateLldpConfig,
} from "../lldp-config.ts";
import {
  currentLldpRuntime,
  lldpLocalReady,
  type LldpRuntime,
} from "../lldp-runtime.ts";

test("LLDP defaults pass strict validation, accept leading dashes, and reject invalid fields", () => {
  assert.equal(isLldpConfig(lldpDefaults), true);
  assert.doesNotThrow(() => validateLldpConfig(lldpDefaults));
  assert.doesNotThrow(() =>
    validateLldpConfig({
      ...lldpDefaults,
      system_description: "-v leading dash with spaces",
      port_description: "--port-dash 0",
    }),
  );
  assert.equal(
    sameLldpConfig(lldpDefaults, {
      ...lldpDefaults,
      agent_mac: lldpDefaults.agent_mac.toUpperCase(),
    }),
    true,
  );
  assert.match(lldpDescription(lldpDefaults), /TTL 20s/);

  assert.throws(() =>
    validateLldpConfig({ ...lldpDefaults, system_name: "bad name" }),
  );
  assert.throws(() =>
    validateLldpConfig({ ...lldpDefaults, system_description: 'bad"quote' }),
  );
  assert.throws(() =>
    validateLldpConfig({ ...lldpDefaults, system_description: "?" }),
  );
  assert.throws(() =>
    validateLldpConfig({ ...lldpDefaults, port_description: "semi;colon" }),
  );
  assert.throws(() =>
    validateLldpConfig({ ...lldpDefaults, port_description: "port?0" }),
  );
  assert.throws(() =>
    validateLldpConfig({ ...lldpDefaults, tx_interval: 0 }),
  );
  assert.throws(() =>
    validateLldpConfig({ ...lldpDefaults, tx_interval: 301 }),
  );
  assert.throws(() =>
    validateLldpConfig({ ...lldpDefaults, tx_hold: 1 }),
  );
  assert.throws(() =>
    validateLldpConfig({ ...lldpDefaults, tx_hold: 11 }),
  );
  assert.throws(() =>
    validateLldpConfig({ ...lldpDefaults, agent_mac: "01:80:c2:00:00:0e" }),
  );
  assert.throws(() =>
    validateLldpConfig({ ...lldpDefaults, test_peer_mac: lldpDefaults.agent_mac }),
  );
});

test("LLDP runtime parser unwraps RuntimeEnvelope, enforces container identity, and checks readiness", () => {
  const cid = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
  const runtimePayload: LldpRuntime = {
    schema_version: 1,
    protocol: "lldp",
    boot_id: "11111111-2222-3333-4444-555555555555",
    runtime_id: "0123456789abcdef0123456789abcdef",
    config_sha256: "abc",
    worker_ready_after_bind: true,
    event_loop_age_ms: 120,
    lldpd: {
      ready: true,
      running: true,
      pid: 8,
      version: "1.0.23",
      receive_only: false,
      expected_ttl: 20,
      chassis: {
        system_name: "plab-lldp-agent",
        chassis_id_type: "mac",
        chassis_id: "02:42:ac:11:88:cc",
      },
      neighbors: [],
    },
    interfaces: {
      management: {
        name: "eth0",
        ifindex: 2,
        iflink: 100,
        mac: "02:42:ac:11:00:02",
        mtu: 1500,
        ipv4: "172.25.0.2",
      },
      data: {
        name: "eth1",
        ifindex: 3,
        iflink: 101,
        mac: "02:42:ac:11:88:cc",
        mtu: 1500,
      },
    },
    counters: {
      tx_frames: 3,
      rx_frames: 2,
      malformed_rx_frames: 1,
      shutdown_rx_frames: 1,
    },
    last_tx: null,
    last_rx: null,
    recent_events: [],
  };

  const validEnvelope: RuntimeEnvelope<LldpRuntime> = {
    available: true,
    source_container_id: cid,
    runtime: runtimePayload,
    sample_age_ms: 15,
  };

  assert.equal(currentLldpRuntime(null, cid), null);
  assert.equal(currentLldpRuntime(validEnvelope, null), null);
  assert.equal(
    currentLldpRuntime({ ...validEnvelope, available: false }, cid),
    null,
  );
  assert.equal(
    currentLldpRuntime(
      { ...validEnvelope, source_container_id: "other-container" },
      cid,
    ),
    null,
  );
  assert.equal(
    currentLldpRuntime(
      {
        ...validEnvelope,
        runtime: { ...runtimePayload, protocol: "profinet" } as unknown as LldpRuntime,
      },
      cid,
    ),
    null,
  );

  const sample = currentLldpRuntime(validEnvelope, cid);
  assert.ok(sample);
  assert.equal(sample.lldpd.pid, 8);
  assert.equal(lldpLocalReady(sample, 150), true);
  assert.equal(lldpLocalReady(sample, 2500), false);
});
