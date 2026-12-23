import { test } from "node:test";
import assert from "node:assert/strict";
import {
  isVxlanConfig,
  normalizeVxlanConfig,
  sameVxlanConfig,
  validateVxlanConfig,
  vxlanCaseLabels,
  vxlanDefaults,
  vxlanDescription,
  vxlanModeLabels,
  vxlanModes,
  vxlanReportLabel,
  type VxlanConfig,
} from "../vxlan-config.ts";

test("defaults and valid boundary VXLAN configs pass validation and MAC canonicalization", () => {
  assert.equal(isVxlanConfig(vxlanDefaults), true);
  assert.doesNotThrow(() => validateVxlanConfig(vxlanDefaults));

  const upperMac: VxlanConfig = {
    ...vxlanDefaults,
    vni: 0,
    reply_padding: 18,
    requester_ip: "0.0.0.0",
    inner_mac: "02:AA:BB:CC:DD:20",
    requester_mac: "02:AA:BB:CC:DD:10",
    peer_ip: "127.0.0.1",
    peer_port: 4790,
  };
  assert.equal(isVxlanConfig(upperMac), true);
  const normalized = normalizeVxlanConfig(upperMac);
  assert.equal(normalized.inner_mac, "02:aa:bb:cc:dd:20");
  assert.equal(normalized.requester_mac, "02:aa:bb:cc:dd:10");
  assert.equal(sameVxlanConfig(upperMac, normalized), true);

  const maxVni: VxlanConfig = {
    ...vxlanDefaults,
    vni: 16777215,
    source_port: 65535,
  };
  assert.doesNotThrow(() => validateVxlanConfig(maxVni));
  assert.equal(sameVxlanConfig(vxlanDefaults, maxVni), false);

  assert.match(vxlanDescription(vxlanDefaults), /4789/);
  assert.match(vxlanDescription(vxlanDefaults), /VNI 1000/);
  assert.match(vxlanReportLabel("ALL", vxlanDefaults), /normal/);
});

test("invalid fields, collisions, MACs, NaN values, and extra keys are rejected", () => {
  assert.equal(isVxlanConfig({ ...vxlanDefaults, extra: 1 }), false);
  assert.equal(
    isVxlanConfig({ ...vxlanDefaults, wire_profile: "invalid" }),
    false,
  );
  assert.equal(
    isVxlanConfig({ ...vxlanDefaults, scenario: { mode: "normal", extra: 1 } }),
    false,
  );

  const invalidCases: VxlanConfig[] = [
    { ...vxlanDefaults, bind_ip: "0.0.0.0" },
    { ...vxlanDefaults, bind_ip: "224.0.0.1" },
    { ...vxlanDefaults, peer_ip: "255.255.255.255" },
    { ...vxlanDefaults, inner_ip: "0.0.0.0" },
    { ...vxlanDefaults, requester_ip: "0.1.2.3" },
    { ...vxlanDefaults, inner_ip: "198.18.0.10" },
    { ...vxlanDefaults, port: 0 },
    { ...vxlanDefaults, port: Number.NaN },
    { ...vxlanDefaults, peer_port: 65536 },
    { ...vxlanDefaults, source_port: 49151 },
    { ...vxlanDefaults, port: 55029 },
    { ...vxlanDefaults, peer_ip: "127.0.0.1", peer_port: 4789 },
    { ...vxlanDefaults, peer_ip: "127.0.0.1", peer_port: 55029 },
    { ...vxlanDefaults, vni: 16777216 },
    { ...vxlanDefaults, vni: -1 },
    { ...vxlanDefaults, inner_mac: "01:00:00:00:00:20" },
    { ...vxlanDefaults, inner_mac: "00:00:00:00:00:00" },
    { ...vxlanDefaults, inner_mac: "02:0:00:00:00:20" },
    { ...vxlanDefaults, inner_mac: "02:00:00:00:00:10" },
    { ...vxlanDefaults, reply_padding: 17 as 0 },
  ];
  for (const invalid of invalidCases) {
    assert.throws(() => validateVxlanConfig(invalid));
  }
});

test("all 11 mode labels and 5 case labels resolve from the bundled guidance catalog", () => {
  for (const mode of vxlanModes) {
    const label = vxlanModeLabels[mode];
    assert.ok(label && label !== "说明暂不可用", `missing mode label for ${mode}`);
  }
  for (const key of [
    "ARP",
    "RESERVED_BITS",
    "REQUEST_THA",
    "INVALID_REQUEST",
    "ALL",
  ]) {
    const label = vxlanCaseLabels[key];
    assert.ok(label && label !== "说明暂不可用", `missing case label for ${key}`);
  }
});
