import { test } from "node:test";
import assert from "node:assert/strict";
import {
  currentVxlanRuntime,
  vxlanRuntimeIsReady,
  type VxlanRuntimeEnvelope,
} from "../vxlan-runtime.ts";

function sampleEnvelope(): VxlanRuntimeEnvelope {
  return {
    available: true,
    source_container_id: "cid-1234",
    sample_age_ms: 10,
    runtime: {
      schema_version: 1,
      protocol: "vxlan",
      boot_id: "00000000-0000-4000-8000-000000000001",
      runtime_id: "0123456789abcdef0123456789abcdef",
      worker_ready_after_bind: true,
      event_loop_age_ms: 15,
      receiver: {
        bind_ip: "127.0.0.1",
        port: 4789,
        source_port: 55029,
        peer_ip: "127.0.0.2",
        peer_port: 4789,
      },
      scenario: { mode: "normal" },
      reply_inner_size: 42,
      vni: 1000,
      counters: {
        received: 2,
        accepted: 2,
        rejected: 0,
        tx_actual: 2,
        normal_replies: 2,
        suppressed: 0,
        log_dropped: 0,
      },
      last_valid_request_age_ms: 50,
      next_request_id: 3,
      next_event_id: 5,
      cache_evictions: 0,
    },
  };
}

test("currentVxlanRuntime matches exact container identity and numeric invariants", () => {
  const env = sampleEnvelope();
  const runtime = currentVxlanRuntime(env, "cid-1234");
  assert.ok(runtime);
  assert.equal(vxlanRuntimeIsReady(runtime, 100), true);
  assert.equal(vxlanRuntimeIsReady(runtime, 2001), false);
  assert.equal(vxlanRuntimeIsReady(runtime, Number.POSITIVE_INFINITY), false);

  assert.equal(currentVxlanRuntime(env, "cid-other"), null);
  assert.equal(currentVxlanRuntime(env, null), null);
  assert.equal(currentVxlanRuntime({ ...env, available: false }, "cid-1234"), null);

  const badCounters = sampleEnvelope();
  badCounters.runtime!.counters.received = -1;
  assert.equal(currentVxlanRuntime(badCounters, "cid-1234"), null);

  const nullAge = sampleEnvelope();
  nullAge.runtime!.last_valid_request_age_ms = null;
  assert.ok(currentVxlanRuntime(nullAge, "cid-1234"));
});
