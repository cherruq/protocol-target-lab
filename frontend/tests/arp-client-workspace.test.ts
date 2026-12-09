import assert from "node:assert/strict";
import { test } from "node:test";
import {
  arpInterfaceSource, arpRequestDefaults, arpRequestPayload, prepareArpSingle, switchArpMode,
  validateArpRequest, type ArpRequestForm, type ModeDrafts,
} from "../src/arp-client-workspace.ts";

const limits = { min_timeout_ms: 10, max_timeout_ms: 60000, max_count: 100, max_interval_ms: 60000 };

test("operation switches restore per-operation addresses and legal scenarios", () => {
  const drafts: ModeDrafts = {};
  const initial = {
    ...arpRequestDefaults, server_ip: "198.18.1.99",
    request_scenario: { mode: "wrong-target-ip" as const }, count: 3,
  };
  const rarp = switchArpMode(initial, "rarp", drafts);
  assert.equal(rarp.request_scenario.mode, "normal");
  assert.equal(rarp.source_ip, null);
  assert.ok(rarp.assigned_ip);
  assert.equal(rarp.count, 3);
  const inarp = switchArpMode(rarp, "inarp", drafts);
  assert.equal(inarp.assigned_ip, null);
  assert.deepEqual(switchArpMode(inarp, "whois", drafts), initial);
});

test("operation-specific validation identifies the first editable field", () => {
  const rarp = switchArpMode(arpRequestDefaults, "rarp", {});
  assert.equal(validateArpRequest(rarp, limits), null);
  assert.equal(validateArpRequest({ ...rarp, assigned_ip: "" }, limits)?.field, "assigned_ip");
  assert.equal(validateArpRequest({ ...arpRequestDefaults, source_ip: "" }, limits)?.field, "source_ip");
  assert.equal(validateArpRequest({ ...arpRequestDefaults, count: 0 }, limits)?.field, "count");
});

test("empty repeat controls do not block single sending or replace valid saved options", () => {
  const draft = { ...arpRequestDefaults, count: NaN, interval_ms: -1 };
  const saved = { ...arpRequestDefaults, count: 6, interval_ms: 1200 };
  assert.deepEqual(prepareArpSingle(draft, saved, limits), saved);
  assert.equal(validateArpRequest(prepareArpSingle(draft, saved, limits), limits), null);
});

test("a chosen interface fills its MAC and only an unambiguous local IPv4", () => {
  const iface = { name: "enp2s0", mac: "02:aa:00:00:00:02", ipv4: ["192.0.2.2"], up: true };
  assert.deepEqual(arpInterfaceSource(iface), { source_mac: iface.mac, source_ip: "192.0.2.2" });
  for (const ipv4 of [[], ["192.0.2.2", "192.0.2.22"]]) {
    assert.deepEqual(arpInterfaceSource({ ...iface, ipv4 }), { source_mac: iface.mac, source_ip: null });
  }
  assert.deepEqual(arpInterfaceSource(), { source_mac: "", source_ip: null });
});

test("host operation switches retain the chosen source without submitting a hidden RARP IPv4", () => {
  const drafts: ModeDrafts = {};
  const initial: ArpRequestForm = {
    ...arpRequestDefaults, link: { mode: "host-interface", interface: "enp2s0" },
    source_mac: "02:aa:00:00:00:02", source_ip: "192.0.2.2",
  };
  const rarp = switchArpMode(initial, "rarp", drafts);
  assert.equal(arpRequestPayload(rarp).source_ip, null);
  assert.equal(arpRequestPayload(rarp).source_mac, initial.source_mac);
  const inarp = switchArpMode(rarp, "inarp", drafts);
  assert.equal(inarp.source_ip, initial.source_ip);
  assert.deepEqual(switchArpMode(inarp, "whois", drafts), initial);
});

test("normal WHOIS strips a previously saved peer while explicit test modes still need it", () => {
  const old = { ...arpRequestDefaults, server_mac: "02:00:00:00:01:20" };
  assert.equal(arpRequestPayload(old).server_mac, null);
  assert.equal(validateArpRequest(arpRequestPayload(old), limits), null);
  const abnormal = { ...old, request_scenario: { mode: "wrong-target-ip" as const } };
  assert.equal(arpRequestPayload(abnormal).server_mac, old.server_mac);
  assert.equal(validateArpRequest({ ...abnormal, server_mac: null }, limits)?.field, "server_mac");
  for (const mode of ["inarp", "rarp", "response-fuzz"] as const) {
    assert.equal(validateArpRequest({ ...switchArpMode(old, mode, {}), server_mac: null }, limits)?.field, "server_mac");
  }
});
