import assert from "node:assert/strict";
import test from "node:test";
import {
  isNtpServerConfig,
  sameNtpServerConfig,
  validateNtpServerConfig,
  type NtpServerConfig,
} from "../../common/ntp-config.ts";

const validBase: NtpServerConfig = {
  bind_ip: "0.0.0.0",
  port: 123,
  stratum: 2,
  allow_cidr: "0.0.0.0/0",
  ratelimit_enabled: false,
  reference_id: "LOCL",
};

test("ntp server config validation accepts valid defaults and rejects invalid fields", () => {
  assert.equal(isNtpServerConfig(validBase), true);
  assert.equal(sameNtpServerConfig(validBase, { ...validBase }), true);
  assert.doesNotThrow(() => validateNtpServerConfig(validBase));
  assert.doesNotThrow(() =>
    validateNtpServerConfig({
      ...validBase,
      bind_ip: "127.0.0.1",
      port: 11230,
      stratum: 15,
      allow_cidr: "192.168.1.0/24",
      ratelimit_enabled: true,
      reference_id: "GPS1",
    }),
  );

  for (const bad of [
    { ...validBase, bind_ip: "224.0.0.1" },
    { ...validBase, bind_ip: "255.255.255.255" },
    { ...validBase, port: 0 },
    { ...validBase, port: Number.NaN },
    { ...validBase, stratum: 0 },
    { ...validBase, stratum: 16 },
    { ...validBase, allow_cidr: "0.0.0.0" },
    { ...validBase, allow_cidr: "10.0.0.0/33" },
    { ...validBase, allow_cidr: "0.0.0.0/0\nallow all" },
    { ...validBase, reference_id: "" },
    { ...validBase, reference_id: "locl" },
    { ...validBase, reference_id: "ABCDE" },
  ]) {
    assert.throws(() => validateNtpServerConfig(bad));
  }
});
