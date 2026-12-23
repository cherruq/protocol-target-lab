import test from "node:test";
import assert from "node:assert/strict";
import {
  changeIgmpLink,
  igmpBuiltinConfigured,
  igmpCaseLabels,
  igmpDefaults,
  igmpLinkModeLabels,
  igmpPlannedCounts,
  igmpVxlanExample,
  isIgmpConfig,
  normalizeIgmpConfig,
  quoteShellCommand,
  sameIgmpConfig,
  validateIgmpConfig,
  type IgmpConfig,
} from "../igmp-config.ts";
import {
  igmpActualCount,
  ownIgmpProgress,
  sampledRemainingMs,
} from "../igmp-progress.ts";
import {
  currentIgmpOwnedLink,
  currentIgmpRuntime,
  igmpForceDescription,
  igmpNativeReportDescription,
  igmpRuntimeIsReady,
  type IgmpRuntime,
} from "../igmp-runtime.ts";

test("IGMP defaults pass strict validation and invalid groups/links are rejected", () => {
  assert.equal(isIgmpConfig(igmpDefaults), true);
  assert.doesNotThrow(() => validateIgmpConfig(igmpDefaults));

  assert.throws(() => validateIgmpConfig({ ...igmpDefaults, groups: [] }));
  assert.throws(() =>
    validateIgmpConfig({ ...igmpDefaults, groups: ["224.0.0.1"] }),
  );
  assert.throws(() =>
    validateIgmpConfig({
      ...igmpDefaults,
      groups: ["239.1.2.3", "239.1.2.3"],
    }),
  );
  assert.throws(() =>
    validateIgmpConfig({
      ...igmpDefaults,
      link: {
        mode: "host-interface",
        interface: "eth0",
        interface_ip: "192.0.2.20",
        peer_interface: "eth0",
      },
    }),
  );
});

test("IGMP owned-vxlan normalizes MAC casing and preserves per-mode link drafts", () => {
  const vxlanCfg: IgmpConfig = {
    ...igmpDefaults,
    link: {
      ...igmpVxlanExample,
      local_inner_mac: "02:AA:BB:CC:DD:20",
      peer_inner_mac: "02:AA:BB:CC:DD:10",
    },
  };
  const normalized = normalizeIgmpConfig(vxlanCfg);
  assert.equal(
    normalized.link.mode === "owned-vxlan" && normalized.link.local_inner_mac,
    "02:aa:bb:cc:dd:20",
  );
  assert.equal(sameIgmpConfig(vxlanCfg, normalized), true);

  const step1 = changeIgmpLink(vxlanCfg, "docker-bridge", {});
  assert.equal(step1.config.link.mode, "docker-bridge");
  const step2 = changeIgmpLink(step1.config, "owned-vxlan", step1.cache);
  assert.deepEqual(step2.config.link, vxlanCfg.link);
});

test("IGMP planned counts, builtin availability, guidance labels, and shell quoting work", () => {
  assert.deepEqual(igmpPlannedCounts("GENERAL_QUERY", 3), {
    checks: 2,
    queries: 2,
    reports: 6,
  });
  assert.deepEqual(igmpPlannedCounts("GROUP_QUERY", 3), {
    checks: 2,
    queries: 2,
    reports: 2,
  });
  assert.deepEqual(igmpPlannedCounts("ALL", 3), {
    checks: 4,
    queries: 4,
    reports: 8,
  });
  assert.equal(igmpBuiltinConfigured(igmpDefaults), true);
  assert.equal(
    igmpBuiltinConfigured({
      ...igmpDefaults,
      link: {
        mode: "host-interface",
        interface: "eth0",
        interface_ip: "192.0.2.20",
        peer_interface: null,
      },
    }),
    false,
  );
  assert.equal(
    quoteShellCommand(["sudo", "python3", "--json", '{"a":1}']),
    `sudo python3 --json '{"a":1}'`,
  );
  assert.ok(igmpCaseLabels.ALL.length > 0);
  assert.ok(igmpLinkModeLabels["docker-bridge"].length > 0);
});

test("IGMP progress enforces run identity and configured group scope", () => {
  const valid = {
    schema_version: 1,
    test_run_id: "run-1",
    sequence: 2,
    phase: "general-query",
    round: 1,
    groups_expected: ["239.192.19.1"],
    groups_covered: ["239.192.19.1"],
    queries_sent: 1,
    reports_matched: 1,
    prequery_reports: 0,
    warmup_remaining_upper_ms: 0,
    elapsed_ms: 3500,
    remaining_ms: 86500,
  };
  assert.deepEqual(ownIgmpProgress(valid, "run-1", ["239.192.19.1"]), valid);
  assert.equal(ownIgmpProgress(valid, "run-2", ["239.192.19.1"]), null);
  assert.equal(
    ownIgmpProgress(
      { ...valid, groups_covered: ["239.9.9.9"] },
      "run-1",
      ["239.192.19.1"],
    ),
    null,
  );
  assert.equal(sampledRemainingMs(5000, 1200), 3800);
  assert.equal(sampledRemainingMs(1000, 5000), 0);
  assert.equal(igmpActualCount({ actual_queries: 4 }, "actual_queries"), 4);
});

test("IGMP runtime snapshot and owned-vxlan receipt invariants are validated", () => {
  const baseRuntime: IgmpRuntime = {
    schema_version: 1,
    protocol: "igmp",
    boot_id: "00000000-0000-4000-8000-000000000001",
    runtime_id: "0123456789abcdef0123456789abcdef",
    config_sha256: "a".repeat(64),
    worker_ready_after_bind: true,
    event_loop_age_ms: 20,
    uptime_ms: 5000,
    link_mode: "docker-bridge",
    kernel: {
      origin: "Linux kernel",
      release: "6.8.0",
      network_namespace: { device: 4, inode: 4026532000 },
    },
    interface: {
      name: "eth0",
      ifindex: 2,
      hardware_type: 1,
      mac: "02:42:ac:11:00:02",
      primary_ipv4: "172.18.0.2",
      prefixlen: 16,
      mtu: 1500,
    },
    membership: {
      udp_socket_inode: 12345,
      udp_local_address: ["172.18.0.2", 41234],
      groups: [
        {
          group: "239.192.19.1",
          joined_age_ms: 4000,
          preexisting_other_refs: 0,
          current_kernel_refs: 1,
          other_refs: 0,
        },
      ],
      other_refs_detected: false,
    },
    parameters: {
      at_join: {
        sysctl_qrv: 2,
        interface_force: 2,
        all_force: 0,
        v2_unsolicited_interval_ms: 10000,
        v3_unsolicited_interval_ms: 1000,
      },
      current: {
        sysctl_qrv: 2,
        interface_force: 2,
        all_force: 0,
        v2_unsolicited_interval_ms: 10000,
        v3_unsolicited_interval_ms: 1000,
      },
      detected_parameter_changes: false,
      sysctl_qrv_at_join: 2,
      qrv_upper_bound_at_join: 2,
      qrv_upper_bound_reason: "forced-v2-compatible sysctl count",
      startup_upper_ms: 13000,
    },
    testability: {
      available: true,
      remaining_warmup_upper_ms: 9000,
      reason: null,
    },
    packet_socket_inode: 12346,
    counters: {
      queries_in: 0,
      reports_out: 1,
      reports_v1_out: 0,
      reports_v2_out: 1,
      reports_v3_out: 0,
      reports_in: 0,
      ignored: 0,
      rejected_capture: 0,
      log_dropped: 0,
    },
    last_query: null,
    last_report: null,
    next_event_id: 2,
    cache_evictions: 0,
  };

  const parsed = currentIgmpRuntime(
    {
      available: true,
      source_container_id: "cid-1",
      runtime: baseRuntime,
      sample_age_ms: 10,
    },
    "cid-1",
  );
  assert.deepEqual(parsed, baseRuntime);
  assert.equal(igmpRuntimeIsReady(parsed, 100), true);
  assert.equal(igmpRuntimeIsReady(parsed, 2500), false);
  assert.match(igmpForceDescription(0), /自动兼容/);
  assert.match(igmpNativeReportDescription(null), /尚无/);

  const owner = "00000000-0000-4000-8000-000000000002";
  const vxlanRuntime: IgmpRuntime = {
    ...baseRuntime,
    link_mode: "owned-vxlan",
    owned_link: {
      ready: true,
      matches_requested: true,
      interface: { ...baseRuntime.interface },
      receipt: {
        schema_version: 1,
        protocol: "igmp-link",
        owner_id: owner,
        atomic_group_id: 12345,
        alias: "protocol-target-lab:igmp:dep:igmp-demo:target:" + owner,
        phase: "ready",
        name: baseRuntime.interface.name,
        ifindex: baseRuntime.interface.ifindex,
        network_namespace: { ...baseRuntime.kernel.network_namespace },
        link_sha256: "b".repeat(64),
      },
    },
  };
  const owned = currentIgmpOwnedLink(vxlanRuntime);
  assert.equal(owned?.ownerId, owner);
  assert.equal(igmpRuntimeIsReady(vxlanRuntime, 50), true);
  assert.equal(
    currentIgmpOwnedLink({
      ...vxlanRuntime,
      owned_link: { ready: false },
    }),
    null,
  );
});
