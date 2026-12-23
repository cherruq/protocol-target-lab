import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  arpClientBudget,
  arpClientDefaults,
  arpClientModeLabels,
  arpClientModes,
  arpClientScenarioLabels,
  arpClientScenarios,
  validArpClientPair,
} from "../arp-client-config.ts";
import {
  arpInterfaceSource,
  arpRequestDefaults,
  arpRequestPayload,
  isNormalWhois,
  prepareArpSingle,
  switchArpMode,
  validateArpRequest,
  type ArpLimits,
  type ModeDrafts,
} from "../arp-client-workspace.ts";

const limits: ArpLimits = {
  min_timeout_ms: 10,
  max_timeout_ms: 60000,
  max_count: 100,
  max_interval_ms: 60000,
};

describe("arp_client config and workspace", () => {
  it("resolves all 15 valid mode/scenario pairs and guidance labels", () => {
    let valid = 0;
    for (const mode of arpClientModes) {
      assert.ok(arpClientModeLabels[mode].length > 0);
      for (const scenario of arpClientScenarios) {
        assert.ok(arpClientScenarioLabels[scenario].length > 0);
        if (validArpClientPair(mode, scenario)) valid++;
      }
    }
    assert.equal(valid, 15);
    assert.equal(validArpClientPair("inarp", "nonzero-whois-tha"), false);
  });

  it("supports normal WHOIS discovery without peer MAC and restores drafts across modes", () => {
    assert.equal(isNormalWhois(arpRequestDefaults), true);
    assert.equal(validateArpRequest(arpRequestDefaults, limits), null);

    const drafts: ModeDrafts = {};
    const rarp = switchArpMode(arpRequestDefaults, "rarp", drafts);
    assert.equal(rarp.mode, "rarp");
    assert.equal(rarp.source_ip, null);
    assert.equal(rarp.assigned_ip, arpClientDefaults.assigned_ip);
    assert.equal(validateArpRequest(rarp, limits), null);

    const inarp = switchArpMode(rarp, "inarp", drafts);
    assert.equal(inarp.mode, "inarp");
    assert.equal(inarp.assigned_ip, null);
    assert.equal(validateArpRequest(inarp, limits), null);

    const back = switchArpMode(inarp, "whois", drafts);
    assert.equal(back.mode, "whois");
    assert.equal(back.server_mac, null);
    assert.equal(arpRequestPayload({ ...back, server_mac: "02:00:00:00:01:20" }).server_mac, null);
  });

  it("auto-fills MAC and single IPv4 from host interface choice", () => {
    assert.deepEqual(
      arpInterfaceSource({
        name: "eth0",
        mac: "02:aa:bb:cc:dd:ee",
        ipv4: ["192.0.2.10"],
        up: true,
      }),
      { source_mac: "02:aa:bb:cc:dd:ee", source_ip: "192.0.2.10" },
    );
    assert.deepEqual(
      arpInterfaceSource({
        name: "eth1",
        mac: "02:aa:bb:cc:dd:ef",
        ipv4: ["192.0.2.10", "192.0.2.11"],
        up: true,
      }),
      { source_mac: "02:aa:bb:cc:dd:ef", source_ip: null },
    );
  });

  it("validates addresses, bounds, and single-send fallback", () => {
    const badMac = validateArpRequest(
      { ...arpRequestDefaults, source_mac: "01:00:00:00:00:01" },
      limits,
    );
    assert.equal(badMac?.field, "source_mac");

    const sameIp = validateArpRequest(
      { ...arpRequestDefaults, source_ip: arpRequestDefaults.server_ip },
      limits,
    );
    assert.equal(sameIp?.field, "source_ip");

    const prepared = prepareArpSingle(
      { ...arpRequestDefaults, count: Number.NaN, interval_ms: -1 },
      arpRequestDefaults,
      limits,
    );
    assert.equal(prepared.count, arpRequestDefaults.count);
    assert.equal(prepared.interval_ms, arpRequestDefaults.interval_ms);
  });

  it("computes bounded test budgets matching backend rules", () => {
    const ok = arpClientBudget(arpClientDefaults, "ALL");
    assert.equal(ok.testable, true);
    assert.equal(ok.total_ms, 26200);

    const tooShort = arpClientBudget(
      { ...arpClientDefaults, timeout_ms: 100 },
      "ALL",
    );
    assert.equal(tooShort.testable, false);
  });
});
