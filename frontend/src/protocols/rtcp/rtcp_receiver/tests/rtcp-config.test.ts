import { test } from "node:test";
import assert from "node:assert/strict";
import {
  isRtcpConfig,
  rtcpCaseLabels,
  rtcpDefaults,
  rtcpDescription,
  sameRtcpConfig,
  validateRtcpConfig,
} from "../rtcp-config.ts";

test("defaults and valid boundary RTCP configs pass strict shape and validation checks", () => {
  assert.equal(isRtcpConfig(rtcpDefaults), true);
  assert.doesNotThrow(() => validateRtcpConfig(rtcpDefaults));

  const minPacket = {
    bind_ip: "127.0.0.1",
    port: 1,
    max_packet_size: 64,
    packet_profile: "sr-sdes" as const,
  };
  const maxPacket = {
    bind_ip: "192.0.2.10",
    port: 65535,
    max_packet_size: 65507,
    packet_profile: "sr-sdes" as const,
  };
  for (const config of [minPacket, maxPacket]) {
    assert.equal(isRtcpConfig(config), true);
    assert.doesNotThrow(() => validateRtcpConfig(config));
  }
  assert.equal(sameRtcpConfig(rtcpDefaults, { ...rtcpDefaults }), true);
  assert.equal(sameRtcpConfig(rtcpDefaults, minPacket), false);
  assert.match(rtcpDescription(rtcpDefaults), /5005/);
  assert.match(rtcpDescription(rtcpDefaults), /18082/);
  assert.match(rtcpDescription(maxPacket), /65,504/);
});

test("invalid profile, IPv4, multicast/broadcast, port, packet size, and extra properties are rejected", () => {
  assert.equal(
    isRtcpConfig({ ...rtcpDefaults, observer_host: "127.0.0.1" }),
    false,
  );
  assert.equal(
    isRtcpConfig({ bind_ip: "0.0.0.0", port: 5005, max_packet_size: 2048 }),
    false,
  );
  assert.equal(
    isRtcpConfig({ ...rtcpDefaults, packet_profile: "rr" }),
    false,
  );

  for (const invalid of [
    { ...rtcpDefaults, packet_profile: "rr" as unknown as "sr-sdes" },
    { ...rtcpDefaults, bind_ip: "not-an-ip" },
    { ...rtcpDefaults, bind_ip: "224.0.0.1" },
    { ...rtcpDefaults, bind_ip: "239.1.1.1" },
    { ...rtcpDefaults, bind_ip: "255.255.255.255" },
    { ...rtcpDefaults, port: 0 },
    { ...rtcpDefaults, port: 65536 },
    { ...rtcpDefaults, port: 5005.5 },
    { ...rtcpDefaults, max_packet_size: 63 },
    { ...rtcpDefaults, max_packet_size: 65508 },
    { ...rtcpDefaults, max_packet_size: Number.NaN },
  ]) {
    assert.throws(() => validateRtcpConfig(invalid));
  }
});

test("case labels resolve from the bundled guidance catalog", () => {
  for (const key of [
    "SR_SDES",
    "REPORT_BLOCKS",
    "SDES_ITEMS",
    "PADDING",
    "ALL",
  ]) {
    const label = rtcpCaseLabels[key];
    assert.ok(label && label !== "说明暂不可用", `missing label for ${key}`);
  }
});
