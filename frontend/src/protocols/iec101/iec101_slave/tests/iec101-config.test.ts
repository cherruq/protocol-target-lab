import assert from "node:assert/strict";
import { test } from "node:test";
import {
  iec101CaseLabels,
  iec101Defaults,
  iec101Description,
  iec101PathLabels,
  isIec101Config,
  sameIec101Config,
  updateIec101Channel,
  validateIec101Config,
  type Iec101Config,
} from "../iec101-config.ts";

function cloneDefaults(): Iec101Config {
  return structuredClone(iec101Defaults);
}

test("IEC 101 accepts configured defaults and single/double channel boundaries", () => {
  assert.doesNotThrow(() => validateIec101Config(iec101Defaults));

  const extreme = cloneDefaults();
  extreme.bind_ip = "127.0.0.1";
  extreme.single = {
    port: 1,
    link_address: 254,
    originator_address: 0,
    common_address: 254,
    single_char_ack: true,
    point: { ioa: 255, value: false },
  };
  extreme.double = {
    port: 65535,
    link_address: 65534,
    originator_address: 255,
    common_address: 65534,
    single_char_ack: true,
    point: { ioa: 16777215, value: false },
  };
  assert.doesNotThrow(() => validateIec101Config(extreme));
});

test("IEC 101 rejects invalid IPv4, ports, widths, duplicate ports, and non-zero single OA", () => {
  for (const bind_ip of [
    "224.0.0.1",
    "239.255.255.255",
    "255.255.255.255",
    "127.000.0.1",
    "::1",
    "host.test",
  ]) {
    assert.throws(() => validateIec101Config({ ...cloneDefaults(), bind_ip }));
  }

  for (const port of [0, 65536, NaN, 1.5]) {
    assert.throws(() =>
      validateIec101Config(updateIec101Channel(cloneDefaults(), "single", { port })),
    );
  }

  assert.throws(() =>
    validateIec101Config(
      updateIec101Channel(cloneDefaults(), "double", {
        port: iec101Defaults.single.port,
      }),
    ),
  );

  assert.throws(() =>
    validateIec101Config(
      updateIec101Channel(cloneDefaults(), "single", { originator_address: 1 }),
    ),
  );

  assert.throws(() =>
    validateIec101Config(
      updateIec101Channel(cloneDefaults(), "single", { link_address: 255 }),
    ),
  );
  assert.throws(() =>
    validateIec101Config(
      updateIec101Channel(cloneDefaults(), "single", { point: { ioa: 256 } }),
    ),
  );
  assert.throws(() =>
    validateIec101Config(
      updateIec101Channel(cloneDefaults(), "double", { common_address: 65535 }),
    ),
  );
  assert.throws(() =>
    validateIec101Config(
      updateIec101Channel(cloneDefaults(), "double", { point: { ioa: 16777216 } }),
    ),
  );
});

test("IEC 101 shape guards, updates, equality, summary, and bundled case labels work", () => {
  assert.equal(isIec101Config(iec101Defaults), true);
  assert.equal(isIec101Config({ ...iec101Defaults, extra: true }), false);
  const badSerial = cloneDefaults();
  badSerial.serial.baud_rate = 115200;
  assert.equal(isIec101Config(badSerial), false);

  const updated = updateIec101Channel(cloneDefaults(), "single", {
    port: 18641,
    point: { value: false },
  });
  assert.equal(updated.single.port, 18641);
  assert.equal(updated.single.point.value, false);
  assert.equal(updated.single.point.ioa, 1);
  assert.deepEqual(updated.double, iec101Defaults.double);

  assert.equal(sameIec101Config(iec101Defaults, cloneDefaults()), true);
  assert.equal(sameIec101Config(iec101Defaults, updated), false);

  const summary = iec101Description(iec101Defaults);
  assert.match(summary, /single（1\/1\/1\/1）TCP 0\.0\.0\.0:24741/);
  assert.match(summary, /double（2\/2\/2\/3）TCP 0\.0\.0\.0:24742/);
  assert.match(summary, /OA 不编码/);
  assert.match(summary, /OA 7/);

  for (const key of ["RESET_STATUS", "CLASS2", "GI", "STREAM", "ALL"]) {
    const label = iec101CaseLabels[key];
    assert.ok(label && label !== "说明暂不可用", `missing label for ${key}`);
  }
  for (const path of ["dual", "single", "double"]) {
    assert.ok(iec101PathLabels[path], `missing path label for ${path}`);
  }
});
