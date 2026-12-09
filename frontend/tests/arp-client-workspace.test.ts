import assert from "node:assert/strict";
import { test } from "node:test";
import {
  arpRequestDefaults, prepareArpSingle, switchArpMode, validateArpRequest, type ModeDrafts,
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
