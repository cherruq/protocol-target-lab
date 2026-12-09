import assert from "node:assert/strict";
import { test } from "node:test";
import { bfdDefaults, changeBfdMode, type BfdConfig } from "../src/bfd-config.ts";
import { bfdPeerObservation, bfdRuntimeIsReady, type BfdRuntime } from "../src/bfd-runtime.ts";
import { bfdEndpointConfig, bfdVerificationIsPrevious, bfdVerificationSummary } from "../src/bfd-workspace.ts";
import { ownProtocolTest, type ProtocolTestRun } from "../src/protocol-tests.ts";

const saved = { ...changeBfdMode(bfdDefaults, "quiet"), peer_ip: "127.0.0.3" };
const active = {
  id: "bfd-demo", status: "running", enabled: true, container_id: "active-container",
  config: saved, applied_config: bfdDefaults, error: null,
};

const runtime: BfdRuntime = {
  schema_version: 1, protocol: "bfd", boot_id: "boot", runtime_id: "runtime",
  worker_ready_after_bind: true, event_loop_age_ms: 0, local_state: "Up", diagnostic: 0,
  remote_state: "Up", remote_discriminator: 21, last_valid_age_ms: 70,
  negotiated_tx_us: 1000000, receive_detection_us: 3000000, epoch_id: 1,
  epoch_peer_discriminator: 21,
  scenario: { mode: "normal", phase: "normal", poll_started: false, poll_completed: false, windows_started: 0 },
  counters: { rx_total: 2, accepted: 2, rejected: 0, tx_periodic: 2, tx_final: 0, suppressed: 0 },
};

const verification: ProtocolTestRun<BfdConfig> = {
  id: "test-one", instance_id: active.id, method: "ALL", path: "session", status: "passed",
  started_at: 1, finished_at: 2, source_container_id: active.container_id, container_name: "test-peer",
  applied_config: bfdDefaults, cleanup_complete: true, error: null,
  report: { passed: true, checks: [{ name: "NORMAL/round-1", passed: true }, { name: "NORMAL/round-2", passed: true }] },
};

test("BFD endpoints use applied values while running, saved values when stopped, and wait for a failed apply", () => {
  assert.deepEqual(bfdEndpointConfig(active, false), { config: bfdDefaults, label: "当前生效配置" });
  assert.deepEqual(bfdEndpointConfig({ ...active, status: "stopped" }, false), { config: saved, label: "下次启动配置" });
  assert.equal(bfdEndpointConfig({ ...active, status: "error" }, false), null);
  assert.equal(bfdEndpointConfig(active, true), null);
  assert.equal(bfdEndpointConfig({ ...active, applied_config: null }, false), null);
});

test("BFD observes Up only with a fresh runtime and retains the last peer announcement after local detection times out", () => {
  assert.equal(bfdRuntimeIsReady(runtime, 800), true);
  assert.equal(bfdRuntimeIsReady(runtime, 2001), false);
  assert.equal(bfdRuntimeIsReady({ ...runtime, worker_ready_after_bind: false }, 0), false);
  assert.equal(bfdRuntimeIsReady(null, 0), false);
  assert.deepEqual(bfdPeerObservation(runtime), { state: "Up", ageMs: 70, timedOut: false, discriminator: 21 });
  assert.equal(bfdPeerObservation({ ...runtime, last_valid_age_ms: null }), null);
  const timedOut = { ...runtime, local_state: "Down", diagnostic: 1, remote_discriminator: 0, last_valid_age_ms: 3001 };
  assert.deepEqual(bfdPeerObservation(timedOut), { state: "Up", ageMs: 3001, timedOut: true, discriminator: null });
  assert.equal(bfdPeerObservation({ ...timedOut, remote_discriminator: 21, last_valid_age_ms: 20 })?.timedOut, false);
});

test("BFD validation shows only its accepted ID and keeps the original source and scenario after reconfiguration", () => {
  assert.equal(ownProtocolTest(verification, active.id, "test-two"), null);
  assert.equal(ownProtocolTest(verification, active.id, verification.id), verification);
  assert.equal(bfdVerificationIsPrevious(verification, active), false);
  assert.equal(bfdVerificationIsPrevious(verification, { ...active, container_id: "new-container" }), true);
  assert.equal(bfdVerificationIsPrevious(verification, { ...active, applied_config: saved }), true);
  assert.equal(bfdVerificationIsPrevious(verification, { ...active, status: "stopped" }), true);
});

test("BFD verification summary uses real returned rounds and the manager's final result", () => {
  const failed: ProtocolTestRun<BfdConfig> = {
    ...verification, status: "failed", report: { passed: false, checks: [{ name: "NORMAL/round-1", passed: false }] },
  };
  assert.equal(bfdVerificationSummary(failed).checks.length, 1);
  assert.equal(bfdVerificationSummary(failed).label, "验证失败");
  const cleanupError: ProtocolTestRun<BfdConfig> = {
    ...verification, status: "error", cleanup_complete: false, error: "cleanup failed",
  };
  assert.deepEqual(bfdVerificationSummary(cleanupError), {
    label: "验证出错", checks: verification.report?.checks, errors: ["cleanup failed"], cleanup: "临时对端容器清理未确认",
  });
  assert.deepEqual(bfdVerificationSummary({ ...verification, status: "error", report: null }).checks, []);
});
