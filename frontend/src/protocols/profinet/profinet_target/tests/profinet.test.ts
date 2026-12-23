import test from "node:test";
import assert from "node:assert/strict";
import {
  isProfinetConfig,
  normalizeProfinetConfig,
  profinetCaseLabels,
  profinetDefaults,
  profinetFScenarios,
  profinetNScenarios,
  profinetReportLabel,
  profinetScenarioLabels,
  quoteShellCommand,
  sameProfinetConfig,
  validateProfinetConfig,
  validateProfinetIpSuite,
  validProfinetInitialName,
  type ProfinetConfig,
} from "../profinet-config.ts";
import {
  currentProfinetRuntime,
  profinetAllLocalReady,
  profinetNativeText,
  type ProfinetRuntime,
} from "../profinet-runtime.ts";
import {
  profinetActualCount,
  profinetResultProblem,
  profinetWriteMethod,
  type ProfinetTestRun,
} from "../profinet-tests.ts";

test("PROFINET defaults pass strict validation and reject bad MAC, station name, IP suite, and truncation", () => {
  assert.equal(isProfinetConfig(profinetDefaults), true);
  assert.doesNotThrow(() => validateProfinetConfig(profinetDefaults));

  assert.throws(() =>
    validateProfinetConfig({
      ...profinetDefaults,
      test_peer_mac: profinetDefaults.dcp.mac,
    }),
  );
  assert.throws(() =>
    validateProfinetConfig({
      ...profinetDefaults,
      test_peer_mac: "01:00:00:00:86:10",
    }),
  );
  assert.throws(() =>
    validateProfinetConfig({
      ...profinetDefaults,
      ptcp_f: { ...profinetDefaults.ptcp_f, truncated_follow_up_size: 15 },
    }),
  );
  assert.throws(() =>
    validateProfinetConfig({
      ...profinetDefaults,
      ptcp_f: { ...profinetDefaults.ptcp_f, truncated_follow_up_size: 46 },
    }),
  );
  assert.throws(() =>
    validateProfinetConfig({
      ...profinetDefaults,
      ptcp_f: {
        ...profinetDefaults.ptcp_f,
        truncated_follow_up_size: Number.NaN,
      },
    }),
  );

  for (const bad of [
    "",
    "UPPER",
    "a..b",
    "-a",
    "a-",
    "1.2.3.4",
    "port-001",
    "port-001-00001",
  ]) {
    assert.equal(validProfinetInitialName(bad), false, bad);
  }
  assert.equal(validProfinetInitialName("protocol-target-lab-profinet"), true);

  assert.doesNotThrow(() =>
    validateProfinetIpSuite({
      ip: "0.0.0.0",
      netmask: "0.0.0.0",
      gateway: "0.0.0.0",
    }),
  );
  assert.throws(() =>
    validateProfinetIpSuite({
      ip: "198.18.86.0",
      netmask: "255.255.255.0",
      gateway: "0.0.0.0",
    }),
  );
  assert.throws(() =>
    validateProfinetIpSuite({
      ip: "198.18.86.20",
      netmask: "255.255.255.0",
      gateway: "198.18.87.1",
    }),
  );
  assert.throws(() =>
    validateProfinetIpSuite({
      ip: "127.0.0.1",
      netmask: "255.255.255.0",
      gateway: "0.0.0.0",
    }),
  );
});

test("PROFINET normalization lowercases MACs and guidance labels cover all scenarios and cases", () => {
  const upper: ProfinetConfig = {
    ...profinetDefaults,
    test_peer_mac: "02:AA:00:00:86:10",
    dcp: { ...profinetDefaults.dcp, mac: "02:BB:00:00:86:20" },
    ptcp_n: { ...profinetDefaults.ptcp_n, mac: "02:CC:00:00:86:21" },
    ptcp_f: { ...profinetDefaults.ptcp_f, mac: "02:DD:00:00:86:22" },
  };
  const normalized = normalizeProfinetConfig(upper);
  assert.equal(normalized.test_peer_mac, "02:aa:00:00:86:10");
  assert.equal(normalized.dcp.mac, "02:bb:00:00:86:20");
  assert.equal(sameProfinetConfig(upper, normalized), true);

  for (const mode of [...profinetNScenarios, ...profinetFScenarios]) {
    assert.ok(profinetScenarioLabels[mode].length > 0, mode);
  }
  for (const method of [
    "ALL",
    "DCP_READ",
    "PTCP_N_DELAY",
    "PTCP_F_DELAY",
    "PTCP_SYNC",
    "PTCP_SYNC_FOLLOW_UP",
    "PTCP_ANNOUNCE",
    "DCP_WRITE_STATION_TEMP",
    "DCP_WRITE_IP_TEMP",
    "DCP_SIGNAL",
  ]) {
    assert.ok(profinetCaseLabels[method].length > 0, method);
  }
  assert.match(profinetReportLabel("ALL", profinetDefaults), /PTCP-N:good/);
  assert.equal(
    quoteShellCommand(["docker", "run", "--config-json", '{"a":1}']),
    `docker run --config-json '{"a":1}'`,
  );
});

test("PROFINET runtime snapshot validation enforces 3-node readiness and strict schema", () => {
  const mkIf = (name: string, ifindex: number, mac: string, iflink: number) => ({
    name,
    ifindex,
    mac,
    hardware_type: 1 as const,
    mtu: 1500,
    ipv4: name === "eth0" ? [{ address: "172.20.0.2", prefixlen: 16 }] : [],
    iflink,
    namespace: "net:[12345]",
  });
  const baseRuntime: ProfinetRuntime = {
    schema_version: 1,
    protocol: "profinet",
    boot_id: "00000000-0000-4000-8000-000000000001",
    runtime_id: "0123456789abcdef0123456789abcdef",
    config_sha256: "a".repeat(64),
    worker_ready_after_bind: true,
    event_loop_age_ms: 40,
    uptime_ms: 15000,
    interfaces: {
      management: mkIf("eth0", 2, "02:42:ac:14:00:02", 10),
      data: mkIf("pn0", 3, "02:00:00:00:86:20", 11),
      ptcp_n: mkIf("pnptcpn", 4, "02:00:00:00:86:21", 3),
      ptcp_f: mkIf("pnptcpf", 5, "02:00:00:00:86:22", 3),
    },
    components: {
      dcp: {
        ready: true,
        pid: 12,
        start_ticks: 45,
        version: "0.2.0",
        commit: "3e650720850e1f31f8a419c8aa135a2e81b44ddb",
        tick_age_ms: 50,
        snapshot_stable: true,
        current: {
          station_name: "protocol-target-lab-profinet",
          ip_suite: profinetDefaults.dcp.initial_ip_suite,
        },
        nonvolatile: {
          station_name: "protocol-target-lab-profinet",
          ip_suite: profinetDefaults.dcp.initial_ip_suite,
        },
      },
      ptcp_n: {
        ready: true,
        mode: "without-follow-up",
        scenario: "good",
        packet_socket_inode: 1234,
        packet_filter: { ethertype: 34962, protocol: "ETH_P_PROFINET" },
        counters: {
          received: 0,
          accepted: 0,
          rejected: 0,
          ignored: 0,
          tx_submitted: 0,
          tx_errors: 0,
          pending_expired: 0,
        },
        pending: 0,
        last_request: null,
        last_output: null,
      },
      ptcp_f: {
        ready: true,
        mode: "with-follow-up",
        scenario: "good",
        packet_socket_inode: 1235,
        packet_filter: { ethertype: 34962, protocol: "ETH_P_PROFINET" },
        counters: {
          received: 0,
          accepted: 0,
          rejected: 0,
          ignored: 0,
          tx_submitted: 0,
          tx_errors: 0,
          pending_expired: 0,
        },
        pending: 0,
        last_request: null,
        last_output: null,
      },
    },
    network_apply: {
      phase: "confirmed",
      sequence: 1,
      requested: null,
      actual_ipv4: [{ address: "198.18.86.20", prefixlen: 24 }],
      actual_routes: [],
      management_unchanged: true,
      confirmed: true,
      error: null,
    },
    storage: {
      path: "/var/lib/protocol-target-lab/profinet-native",
      abi: "pnet-v0.2.0-linux-x86_64-v1",
      owner_nonce: "0123456789abcdef0123456789abcdef",
      writer_locked: true,
      initialized: true,
      validation: "valid",
      durability: "native-save-observed-not-fsync-certified",
      files: [],
      native_nonvolatile_matches_saved: true,
      error: null,
    },
    signal: {
      software_only: true,
      state: false,
      transitions: 0,
      last_transition_ms: null,
      history: [],
    },
    capture: {
      packet_socket_inode: 1236,
      received: 0,
      outgoing: 0,
      errors: 0,
      native_packet_pid_attribution: false,
    },
    next_event_id: 1,
    cache_evictions: 0,
  };

  const parsed = currentProfinetRuntime(
    {
      available: true,
      source_container_id: "cid-pn",
      runtime: baseRuntime,
      sample_age_ms: 10,
    },
    "cid-pn",
  );
  assert.deepEqual(parsed, baseRuntime);
  assert.equal(profinetAllLocalReady(parsed, 100, 100), true);
  assert.equal(profinetAllLocalReady(parsed, 2500, 100), false);
  assert.equal(profinetAllLocalReady(parsed, 100, 2500), false);
  assert.equal(
    currentProfinetRuntime(
      {
        available: true,
        source_container_id: "other",
        runtime: baseRuntime,
      },
      "cid-pn",
    ),
    null,
  );
  assert.match(
    profinetNativeText({
      station_name: "",
      ip_suite: { ip: "0.0.0.0", netmask: "0.0.0.0", gateway: "0.0.0.0" },
    }),
    /空字符串/,
  );
});

test("PROFINET test sanity enforces check counts, packet accounting, and temporary write restoration", () => {
  const okAll: ProfinetTestRun = {
    id: "run-1",
    instance_id: "profinet-demo",
    method: "ALL",
    path: "suite",
    status: "passed",
    started_at: 1,
    finished_at: 2,
    source_container_id: "cid-1",
    container_name: "plab-test-1",
    applied_config: profinetDefaults,
    report: {
      passed: true,
      exit_code: 0,
      checks: Array.from({ length: 24 }, (_, i) => ({
        name: `check-${i}`,
        passed: true,
      })),
      summary: {
        total: 24,
        passed: 24,
        failed: 0,
        actual_requests: 26,
        actual_responses: 26,
        matched_responses: 20,
        other_node_responses: 6,
        unexpected_responses: 0,
      },
    },
    error: null,
    cleanup_complete: true,
  };
  assert.equal(profinetResultProblem(okAll), null);
  assert.ok(
    profinetResultProblem({
      ...okAll,
      report: {
        ...okAll.report!,
        summary: { ...okAll.report!.summary!, unexpected_responses: 1 },
      },
    }),
  );

  assert.equal(profinetWriteMethod("DCP_WRITE_STATION_TEMP"), true);
  assert.equal(profinetWriteMethod("ALL"), false);
  assert.equal(profinetActualCount({ actual_requests: 26 }, "actual_requests"), 26);

  const badWrite: ProfinetTestRun = {
    ...okAll,
    method: "DCP_WRITE_STATION_TEMP",
    report: {
      passed: true,
      restoration_complete: false,
      exit_code: 0,
      checks: [{ name: "DCP_WRITE_STATION_TEMP", passed: true }],
      summary: {
        total: 1,
        passed: 1,
        failed: 0,
        actual_requests: 4,
        actual_responses: 4,
        matched_responses: 4,
        other_node_responses: 0,
        unexpected_responses: 0,
      },
    },
  };
  assert.ok(profinetResultProblem(badWrite));
  assert.equal(
    profinetResultProblem({
      ...badWrite,
      report: { ...badWrite.report!, restoration_complete: true },
    }),
    null,
  );
});
