import test from "node:test";
import assert from "node:assert/strict";
import {
  changeMplsLink,
  isMplsConfig,
  mplsCaseLabels,
  mplsDefaults,
  mplsLinkModeLabels,
  mplsReportLabel,
  mplsScenarioLabels,
  mplsScenarios,
  normalizeMplsConfig,
  quoteShellCommand,
  sameMplsConfig,
  validateMplsConfig,
  type MplsConfig,
} from "../mpls-config.ts";
import {
  currentMplsRuntime,
  mplsRuntimeIsReady,
  type MplsRuntime,
} from "../mpls-runtime.ts";
import {
  mplsResultOutcome,
  mplsResultProblem,
  mplsUnexpectedCount,
  mplsUnexpectedPeer,
  type MplsTestRun,
} from "../mpls-tests.ts";

test("MPLS defaults pass strict validation and invalid fields are rejected", () => {
  assert.equal(isMplsConfig(mplsDefaults), true);
  assert.doesNotThrow(() => validateMplsConfig(mplsDefaults));

  assert.throws(() => validateMplsConfig({ ...mplsDefaults, label: 15 }));
  assert.throws(() =>
    validateMplsConfig({ ...mplsDefaults, label: 1_048_576 }),
  );
  assert.throws(() =>
    validateMplsConfig({ ...mplsDefaults, label: Number.NaN }),
  );
  assert.throws(() => validateMplsConfig({ ...mplsDefaults, reply_ttl: 0 }));
  assert.throws(() => validateMplsConfig({ ...mplsDefaults, reply_ttl: 256 }));
  assert.throws(() =>
    validateMplsConfig({ ...mplsDefaults, source_ip: mplsDefaults.client_ip }),
  );
  assert.throws(() =>
    validateMplsConfig({ ...mplsDefaults, source_ip: "224.0.0.1" }),
  );
  assert.throws(() =>
    validateMplsConfig({
      ...mplsDefaults,
      client_mac: mplsDefaults.source_mac,
    }),
  );
  assert.throws(() =>
    validateMplsConfig({ ...mplsDefaults, source_mac: "01:00:00:00:58:20" }),
  );
  assert.throws(() =>
    validateMplsConfig({
      ...mplsDefaults,
      link: { mode: "host-interface", interface: ".bad" },
    }),
  );
});

test("MPLS normalization lowercases MACs and preserves cached host interface", () => {
  const mixed: MplsConfig = {
    ...mplsDefaults,
    source_mac: "02:AA:BB:CC:58:20",
    client_mac: "02:AA:BB:CC:58:10",
  };
  const normalized = normalizeMplsConfig(mixed);
  assert.equal(normalized.source_mac, "02:aa:bb:cc:58:20");
  assert.equal(normalized.client_mac, "02:aa:bb:cc:58:10");
  assert.equal(sameMplsConfig(mixed, normalized), true);

  const host = changeMplsLink(normalized, "host-interface", "eth2");
  assert.deepEqual(host.link, { mode: "host-interface", interface: "eth2" });
  const back = changeMplsLink(host, "docker-bridge", "eth2");
  assert.deepEqual(back.link, { mode: "docker-bridge" });
});

test("MPLS guidance labels cover all scenarios, links, and cases", () => {
  for (const mode of mplsScenarios) {
    assert.ok(mplsScenarioLabels[mode].length > 0, mode);
  }
  assert.ok(mplsLinkModeLabels["docker-bridge"].length > 0);
  assert.ok(mplsLinkModeLabels["host-interface"].length > 0);
  for (const c of [
    "ECHO",
    "TC_TTL",
    "PADDING",
    "INVALID_REQUEST",
    "ALL",
    "TX_BOUNDARY",
  ]) {
    assert.ok(mplsCaseLabels[c].length > 0, c);
  }
  assert.match(mplsReportLabel("ALL", mplsDefaults), /normal/);
  assert.equal(
    quoteShellCommand(["docker", "run", "--config-json", '{"a":1}']),
    `docker run --config-json '{"a":1}'`,
  );
});

test("MPLS runtime snapshot validation enforces filter, heartbeat, and counters", () => {
  const baseRuntime: MplsRuntime = {
    schema_version: 1,
    protocol: "mpls",
    boot_id: "00000000-0000-4000-8000-000000000001",
    runtime_id: "0123456789abcdef0123456789abcdef",
    config_sha256: "a".repeat(64),
    worker_ready_after_bind: true,
    event_loop_age_ms: 40,
    uptime_ms: 12000,
    interface: {
      name: "eth0",
      ifindex: 4,
      hardware_type: 1,
      mac: "02:00:00:00:58:20",
      mtu: 1500,
    },
    link_mode: "docker-bridge",
    scenario: "normal",
    label: 58,
    reply_ttl: 64,
    packet_auxdata: true,
    filter: {
      name: "mpls-unicast-ethertype-v1",
      attached: true,
      instructions: [
        [40, 0, 0, 12],
        [21, 0, 1, 0x8847],
        [6, 0, 0, 4_294_967_295],
        [6, 0, 0, 0],
      ],
      sha256: "2664965342338e0a1e0ef77583475f3467f8d5047cbe258cf3c8e0b5e5c157c2",
      packet_socket_inode: 55555,
    },
    counters: {
      rx_frames: 2,
      accepted: 2,
      rejected: 0,
      expired: 0,
      tx_submitted: 2,
      suppressed: 0,
      tx_error: 0,
      ignored: 0,
      log_dropped: 0,
    },
    last_request: null,
    last_output: null,
    next_event_id: 5,
  };
  const parsed = currentMplsRuntime(
    {
      available: true,
      source_container_id: "cid-mpls",
      runtime: baseRuntime,
      sample_age_ms: 10,
    },
    "cid-mpls",
  );
  assert.deepEqual(parsed, baseRuntime);
  assert.equal(mplsRuntimeIsReady(parsed, 100), true);
  assert.equal(mplsRuntimeIsReady(parsed, 2500), false);
  assert.equal(
    currentMplsRuntime(
      {
        available: true,
        source_container_id: "cid-other",
        runtime: baseRuntime,
      },
      "cid-mpls",
    ),
    null,
  );
});

test("MPLS test sanity rejects inconsistent passes and identifies environment_limited", () => {
  const okAll: MplsTestRun = {
    id: "run-1",
    instance_id: "mpls-demo",
    method: "ALL",
    path: "echo",
    status: "passed",
    started_at: 1,
    finished_at: 2,
    source_container_id: "cid-1",
    container_name: "plab-test-1",
    applied_config: mplsDefaults,
    report: {
      passed: true,
      verification_schema: 2,
      verification_layer: "ethernet_receive",
      outcome: "passed",
      exit_code: 0,
      checks: Array.from({ length: 8 }, (_, i) => ({
        name: `c${i}`,
        passed: true,
        classification: "passed",
      })),
      summary: {
        total: 8,
        passed: 8,
        failed: 0,
        environment_limited: 0,
        actual_requests: 8,
        actual_responses: 6,
        unexpected_responses: 0,
      },
    },
    error: null,
    cleanup_complete: true,
  };
  assert.equal(mplsResultProblem(okAll), null);
  assert.ok(
    mplsResultProblem({
      ...okAll,
      report: { ...okAll.report!, checks: [] },
    }),
  );

  const shortCfg: MplsConfig = {
    ...mplsDefaults,
    scenario: { mode: "short-ethernet" },
  };
  const limitedRun: MplsTestRun = {
    ...okAll,
    status: "failed",
    applied_config: shortCfg,
    report: {
      passed: false,
      verification_schema: 2,
      verification_layer: "ethernet_receive",
      outcome: "environment_limited",
      exit_code: 1,
      checks: Array.from({ length: 8 }, (_, i) => ({
        name: `c${i}`,
        passed: i >= 6,
        classification: i >= 6 ? "passed" : "environment_limited",
        environment_unavailable: i < 6,
      })),
      summary: {
        total: 8,
        passed: 2,
        failed: 0,
        environment_limited: 6,
        actual_requests: 8,
        actual_responses: 0,
        unexpected_responses: 0,
      },
    },
  };
  assert.equal(mplsResultOutcome(limitedRun), "environment_limited");
  assert.equal(mplsUnexpectedCount({ unexpected_responses: 3 }), 3);
  assert.equal(mplsUnexpectedCount({}), null);
  const peer = mplsUnexpectedPeer({
    unexpected_peer: Array.from({ length: 10 }, (_, i) => ({ id: i })),
    unexpected_peer_total: 12,
    unexpected_peer_truncated: true,
  });
  assert.equal(peer?.frames.length, 8);
  assert.equal(peer?.total, 12);
  assert.equal(peer?.serverTruncated, true);
  assert.equal(peer?.displayTruncated, true);
});
