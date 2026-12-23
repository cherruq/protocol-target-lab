import assert from "node:assert/strict";
import { test } from "node:test";
import {
  dnsCaseLabels,
  dnsConnectionCommands,
  dnsDefaults,
  dnsDescription,
  isDnsConfig,
  normalizeDnsName,
  sameDnsConfig,
  validateDnsConfig,
} from "../dns-config.ts";

test("DNS validates bind address, ports, transports, and TLS port separation", () => {
  assert.doesNotThrow(() => validateDnsConfig(dnsDefaults));
  assert.doesNotThrow(() =>
    validateDnsConfig({
      ...dnsDefaults,
      udp_enabled: false,
      tcp_enabled: false,
      tls_enabled: true,
    }),
  );
  // UDP + TLS may share a port number when plain TCP is disabled.
  assert.doesNotThrow(() =>
    validateDnsConfig({
      ...dnsDefaults,
      tcp_enabled: false,
      tls_enabled: true,
      tls_port: dnsDefaults.port,
    }),
  );
  for (const invalid of [
    { ...dnsDefaults, bind_ip: "224.0.0.1" },
    { ...dnsDefaults, bind_ip: "255.255.255.255" },
    { ...dnsDefaults, bind_ip: "not-an-ip" },
    { ...dnsDefaults, port: 0 },
    { ...dnsDefaults, port: 65536 },
    { ...dnsDefaults, udp_enabled: false, tcp_enabled: false, tls_enabled: false },
    { ...dnsDefaults, tls_enabled: true, tls_port: dnsDefaults.port },
    { ...dnsDefaults, tls_port: 0 },
    {
      ...dnsDefaults,
      response_profile: "legacy-fixtures" as const,
      fixture_set: "short" as const,
      tcp_enabled: true,
    },
  ]) {
    assert.throws(() => validateDnsConfig(invalid));
  }
  assert.doesNotThrow(() =>
    validateDnsConfig({
      ...dnsDefaults,
      response_profile: "legacy-fixtures",
      fixture_set: "short",
      udp_enabled: true,
      tcp_enabled: false,
      tls_enabled: false,
    }),
  );
});

test("DNS validates A/AAAA records, RRset TTL consistency, duplicates, and bounds", () => {
  assert.equal(normalizeDnsName("DEVICE.Test."), "device.test");
  for (const badName of ["", "bad..test", "-bad.test", "bad_.test", "device.test..", "é.test"]) {
    assert.throws(() => normalizeDnsName(badName), Error, badName);
  }
  assert.doesNotThrow(() =>
    validateDnsConfig({
      ...dnsDefaults,
      records: [
        { name: "device.test", record_type: "A", value: "192.0.2.28", ttl: 60 },
        { name: "DEVICE.test.", record_type: "AAAA", value: "2001:db8::28", ttl: 120 },
      ],
    }),
  );
  // Duplicate canonical record rejected
  assert.throws(() =>
    validateDnsConfig({
      ...dnsDefaults,
      records: [
        { name: "device.test", record_type: "A", value: "192.0.2.28", ttl: 60 },
        { name: "DEVICE.TEST.", record_type: "A", value: "192.0.2.28", ttl: 60 },
      ],
    }),
  );
  // Mismatched TTL in same RRset rejected
  assert.throws(() =>
    validateDnsConfig({
      ...dnsDefaults,
      records: [
        { name: "device.test", record_type: "A", value: "192.0.2.28", ttl: 60 },
        { name: "device.test", record_type: "A", value: "192.0.2.29", ttl: 61 },
      ],
    }),
  );
  // >16 addresses per RRset rejected
  assert.throws(() =>
    validateDnsConfig({
      ...dnsDefaults,
      records: Array.from({ length: 17 }, (_, i) => ({
        name: "device.test",
        record_type: "A" as const,
        value: `192.0.2.${i + 1}`,
        ttl: 60,
      })),
    }),
  );
  // Empty records rejected
  assert.throws(() => validateDnsConfig({ ...dnsDefaults, records: [] }));
});

test("DNS shape checks, equality, commands, description, and guidance labels work", () => {
  assert.equal(isDnsConfig(dnsDefaults), true);
  assert.equal(isDnsConfig({ ...dnsDefaults, extra: 1 }), false);
  assert.equal(
    sameDnsConfig(dnsDefaults, {
      bind_ip: "0.0.0.0",
      port: 15353,
      udp_enabled: true,
      tcp_enabled: true,
      records: dnsDefaults.records,
    }),
    true,
  );
  const summary = dnsDescription({
    ...dnsDefaults,
    tls_enabled: true,
    tls_port: 18530,
  });
  assert.match(summary, /0\.0\.0\.0:15353/);
  assert.match(summary, /TLS:18530/);

  const commands = dnsConnectionCommands({
    ...dnsDefaults,
    tls_enabled: true,
    tls_port: 18530,
  });
  assert.ok(commands.some((cmd) => cmd.includes("+notcp")));
  assert.ok(commands.some((cmd) => cmd.includes("+tcp")));
  assert.ok(commands.some((cmd) => cmd.includes("openssl s_client")));
  assert.ok(commands.some((cmd) => cmd.includes("plabctl invoke dns_server")));

  assert.deepEqual(
    dnsConnectionCommands({
      ...dnsDefaults,
      response_profile: "legacy-fixtures",
    }),
    ["plabctl invoke dns_server --input request.json"],
  );

  for (const key of ["UDP", "TCP", "TLS", "ALL"]) {
    const label = dnsCaseLabels[key];
    assert.ok(label && label !== "说明暂不可用", `missing label for ${key}`);
  }
});
