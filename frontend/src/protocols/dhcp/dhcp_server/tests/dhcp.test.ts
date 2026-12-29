import test from "node:test";
import assert from "node:assert/strict";
import type { RuntimeEnvelope } from "../../../../shared/runtime-status.ts";
import {
  dhcpDefaults,
  dhcpDescription,
  isDhcpConfig,
  sameDhcpConfig,
  validateDhcpConfig,
} from "../dhcp-config.ts";
import {
  currentDhcpRuntime,
  dhcpLocalReady,
  type DhcpRuntime,
} from "../dhcp-runtime.ts";

test("DHCP defaults pass strict validation and reject invalid subnet/pool/options", () => {
  assert.equal(isDhcpConfig(dhcpDefaults), true);
  assert.doesNotThrow(() => validateDhcpConfig(dhcpDefaults));
  assert.doesNotThrow(() =>
    validateDhcpConfig({
      ...dhcpDefaults,
      router_ip: "",
      dns_server_ip: "",
      domain_name: "",
      authoritative: false,
      lease_seconds: 120,
    }),
  );
  assert.equal(
    sameDhcpConfig(dhcpDefaults, {
      ...dhcpDefaults,
      test_peer_mac: dhcpDefaults.test_peer_mac.toUpperCase(),
    }),
    true,
  );
  assert.match(dhcpDescription(dhcpDefaults), /10\.240\.67\.0\/24/);

  assert.throws(() =>
    validateDhcpConfig({ ...dhcpDefaults, subnet_cidr: "8.8.8.0/24" }),
  );
  assert.throws(() =>
    validateDhcpConfig({ ...dhcpDefaults, subnet_cidr: "10.240.67.1/24" }),
  );
  assert.throws(() =>
    validateDhcpConfig({ ...dhcpDefaults, subnet_cidr: "10.240.67.0/29" }),
  );
  assert.throws(() =>
    validateDhcpConfig({ ...dhcpDefaults, server_ip: "10.240.67.1" }),
  );
  assert.throws(() =>
    validateDhcpConfig({
      ...dhcpDefaults,
      pool_start: "10.240.67.2",
      pool_end: "10.240.67.10",
    }),
  );
  assert.throws(() =>
    validateDhcpConfig({
      ...dhcpDefaults,
      pool_start: "10.240.67.10",
      pool_end: "10.240.67.220",
    }),
  );
  assert.throws(() =>
    validateDhcpConfig({ ...dhcpDefaults, lease_seconds: 119 }),
  );
  assert.throws(() =>
    validateDhcpConfig({ ...dhcpDefaults, lease_seconds: Number.NaN }),
  );
  assert.throws(() =>
    validateDhcpConfig({ ...dhcpDefaults, router_ip: "127.0.0.1" }),
  );
  assert.throws(() =>
    validateDhcpConfig({ ...dhcpDefaults, dns_server_ip: "224.0.0.1" }),
  );
  assert.throws(() =>
    validateDhcpConfig({ ...dhcpDefaults, domain_name: "evil,inject=1" }),
  );
  assert.throws(() =>
    validateDhcpConfig({ ...dhcpDefaults, test_peer_mac: "01:80:c2:00:00:0e" }),
  );
});

test("DHCP runtime parser unwraps RuntimeEnvelope, enforces container identity, and checks readiness", () => {
  const cid = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
  const runtimePayload: DhcpRuntime = {
    schema_version: 1,
    protocol: "dhcp",
    boot_id: "11111111-2222-3333-4444-555555555555",
    runtime_id: "0123456789abcdef0123456789abcdef",
    config_sha256: "abc",
    worker_ready_after_bind: true,
    event_loop_age_ms: 85,
    dnsmasq: {
      ready: true,
      running: true,
      pid: 11,
      version: "2.90",
      authoritative: true,
      subnet_cidr: "10.240.67.0/24",
      server_ip: "10.240.67.2",
      gateway_ip: "10.240.67.1",
      pool_start: "10.240.67.50",
      pool_end: "10.240.67.150",
      lease_seconds: 300,
      leases: [
        {
          expiry: 1700000300,
          expires_in_seconds: 280,
          mac: "02:42:ac:11:67:01",
          ip: "10.240.67.50",
          hostname: "plab-dhcp-abc",
          client_id: "01:02:42:ac:11:67:01",
        },
      ],
    },
    interfaces: {
      management: {
        name: "eth0",
        ifindex: 2,
        iflink: 100,
        mac: "02:42:ac:12:00:02",
        mtu: 1500,
        ipv4: "172.26.0.2",
      },
      data: {
        name: "eth1",
        ifindex: 3,
        iflink: 101,
        mac: "02:42:0a:f0:43:02",
        mtu: 1500,
        ipv4: "10.240.67.2",
      },
    },
    counters: {
      discover: 2,
      offer: 2,
      request: 1,
      ack: 1,
      nak: 1,
      release: 1,
      decline: 0,
      inform: 0,
      malformed: 1,
    },
    last_packet: null,
    recent_events: [],
  };

  const validEnvelope: RuntimeEnvelope<DhcpRuntime> = {
    available: true,
    source_container_id: cid,
    runtime: runtimePayload,
    sample_age_ms: 12,
  };

  assert.equal(currentDhcpRuntime(null, cid), null);
  assert.equal(currentDhcpRuntime(validEnvelope, null), null);
  assert.equal(
    currentDhcpRuntime({ ...validEnvelope, available: false }, cid),
    null,
  );
  assert.equal(
    currentDhcpRuntime(
      { ...validEnvelope, source_container_id: "other-container" },
      cid,
    ),
    null,
  );
  assert.equal(
    currentDhcpRuntime(
      {
        ...validEnvelope,
        runtime: { ...runtimePayload, protocol: "lldp" } as unknown as DhcpRuntime,
      },
      cid,
    ),
    null,
  );

  const sample = currentDhcpRuntime(validEnvelope, cid);
  assert.ok(sample);
  assert.equal(sample.dnsmasq.pid, 11);
  assert.equal(sample.dnsmasq.leases.length, 1);
  assert.equal(sample.counters.ack, 1);
  assert.equal(dhcpLocalReady(sample, 100), true);
  assert.equal(dhcpLocalReady(sample, 2500), false);
});
