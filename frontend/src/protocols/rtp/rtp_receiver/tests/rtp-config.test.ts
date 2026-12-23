import { test } from "node:test";
import assert from "node:assert/strict";
import {
  isRtpConfig,
  rtpCaseLabels,
  rtpDefaults,
  rtpDescription,
  sameRtpConfig,
  validateRtpConfig,
} from "../rtp-config.ts";

test("defaults and valid boundary RTP configs pass strict shape and validation checks", () => {
  assert.equal(isRtpConfig(rtpDefaults), true);
  assert.doesNotThrow(() => validateRtpConfig(rtpDefaults));

  const minPacket = { bind_ip: "127.0.0.1", port: 1, max_packet_size: 64 };
  const maxPacket = { bind_ip: "192.0.2.10", port: 65535, max_packet_size: 65507 };
  for (const config of [minPacket, maxPacket]) {
    assert.equal(isRtpConfig(config), true);
    assert.doesNotThrow(() => validateRtpConfig(config));
  }
  assert.equal(sameRtpConfig(rtpDefaults, { ...rtpDefaults }), true);
  assert.equal(sameRtpConfig(rtpDefaults, minPacket), false);
  assert.match(rtpDescription(rtpDefaults), /5004/);
  assert.match(rtpDescription(minPacket), /64/);
});

test("invalid IPv4, multicast/broadcast, port, packet size, and extra properties are rejected", () => {
  assert.equal(isRtpConfig({ ...rtpDefaults, observer_host: "127.0.0.1" }), false);
  assert.equal(isRtpConfig({ bind_ip: "0.0.0.0", port: 5004 }), false);

  for (const invalid of [
    { ...rtpDefaults, bind_ip: "not-an-ip" },
    { ...rtpDefaults, bind_ip: "224.0.0.1" },
    { ...rtpDefaults, bind_ip: "239.1.1.1" },
    { ...rtpDefaults, bind_ip: "255.255.255.255" },
    { ...rtpDefaults, port: 0 },
    { ...rtpDefaults, port: 65536 },
    { ...rtpDefaults, port: 5004.5 },
    { ...rtpDefaults, max_packet_size: 63 },
    { ...rtpDefaults, max_packet_size: 65508 },
    { ...rtpDefaults, max_packet_size: Number.NaN },
  ]) {
    assert.throws(() => validateRtpConfig(invalid));
  }
});

test("case labels resolve from the bundled guidance catalog", () => {
  for (const key of ["BASIC", "CSRC_EXTENSION", "PADDING", "SEQUENCE", "ALL"]) {
    const label = rtpCaseLabels[key];
    assert.ok(label && label !== "说明暂不可用", `missing label for ${key}`);
  }
});
