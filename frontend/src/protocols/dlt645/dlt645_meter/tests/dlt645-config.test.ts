import { test } from "node:test";
import assert from "node:assert/strict";
import {
  dlt645CaseLabels,
  dlt645Defaults,
  dlt645Description,
  dlt645FixtureDefaults,
  isDlt645Config,
  sameDlt645Config,
  validateDlt645Config,
} from "../dlt645-config.ts";

test("defaults and valid fixture configs pass strict shape and validation checks", () => {
  assert.equal(isDlt645Config(dlt645Defaults), true);
  assert.doesNotThrow(() => validateDlt645Config(dlt645Defaults));

  const fixtureConfig = {
    ...dlt645Defaults,
    programming_key_enabled: true,
    security: { ...dlt645FixtureDefaults },
  };
  assert.equal(isDlt645Config(fixtureConfig), true);
  assert.doesNotThrow(() => validateDlt645Config(fixtureConfig));
  assert.equal(sameDlt645Config(dlt645Defaults, { ...dlt645Defaults }), true);
  assert.equal(sameDlt645Config(dlt645Defaults, fixtureConfig), false);
  assert.match(dlt645Description(dlt645Defaults), /20645/);
  assert.match(dlt645Description(fixtureConfig), /07000001/);
});

test("invalid fields, extra properties, broadcast address, and bad fixture hex are rejected", () => {
  assert.equal(
    isDlt645Config({ ...dlt645Defaults, extra: true }),
    false,
  );
  assert.equal(
    isDlt645Config({ ...dlt645Defaults, security: { mode: "reject", extra: 1 } }),
    false,
  );

  for (const invalid of [
    { ...dlt645Defaults, bind_ip: "224.0.0.1" },
    { ...dlt645Defaults, bind_ip: "255.255.255.255" },
    { ...dlt645Defaults, bind_ip: "not-an-ip" },
    { ...dlt645Defaults, port: 0 },
    { ...dlt645Defaults, port: 70000 },
    { ...dlt645Defaults, meter_address: "999999999999" },
    { ...dlt645Defaults, meter_address: "12345" },
    { ...dlt645Defaults, energy_hundredths: 100000000 },
    { ...dlt645Defaults, period_minutes: 0 },
    { ...dlt645Defaults, period_minutes: 100 },
    { ...dlt645Defaults, max_connections: 0 },
    { ...dlt645Defaults, max_connections: 129 },
    {
      ...dlt645Defaults,
      security: { ...dlt645FixtureDefaults, request_di: "07000004" },
    },
    {
      ...dlt645Defaults,
      security: { ...dlt645FixtureDefaults, response_di: "070000FE" },
    },
    {
      ...dlt645Defaults,
      security: { ...dlt645FixtureDefaults, request_hex: "ZZZZZZZZZZZZZZZZ" },
    },
  ]) {
    assert.throws(() => validateDlt645Config(invalid));
  }
});

test("case labels resolve from the bundled guidance catalog", () => {
  for (const key of [
    "READ_ADDRESS",
    "READ_DATA",
    "STREAM",
    "ERROR_RESPONSE",
    "WRITE_PERIOD",
    "SECURITY_FIXTURE",
    "ALL",
  ]) {
    const label = dlt645CaseLabels[key];
    assert.ok(label && label !== "说明暂不可用", `missing label for ${key}`);
  }
});
