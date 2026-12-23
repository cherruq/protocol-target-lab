import assert from "node:assert/strict";
import { test } from "node:test";
import {
  FLOAT32_MAX,
  iec104CaseLabels,
  iec104Defaults,
  iec104StartupDescription,
  isIec104Config,
  parseMeasuredValue,
  sameIec104Config,
  validateIec104Config,
  type Iec104Config,
} from "../iec104-config.ts";

function cloneDefaults(): Iec104Config {
  return structuredClone(iec104Defaults);
}

test("IEC 104 accepts configured defaults and CA/IOA/float32 boundaries", () => {
  assert.doesNotThrow(() => validateIec104Config(iec104Defaults));

  const extreme = cloneDefaults();
  extreme.bind_ip = "127.0.0.1";
  extreme.port = 65535;
  extreme.max_connections = 64;
  extreme.points.single = { ca: 65534, ioa: 16777215, value: true };
  extreme.points.measured = { ca: 65534, ioa: 16777214, value: -FLOAT32_MAX };
  extreme.points.command = { ca: 1, ioa: 1 };
  assert.doesNotThrow(() => validateIec104Config(extreme));

  const minBound = cloneDefaults();
  minBound.port = 1;
  minBound.max_connections = 1;
  minBound.points.measured.value = FLOAT32_MAX;
  assert.doesNotThrow(() => validateIec104Config(minBound));
});

test("IEC 104 rejects invalid IPv4, ports, connections, addresses, duplicates, and float32 overflow", () => {
  for (const bind_ip of [
    "224.0.0.1",
    "239.255.255.255",
    "255.255.255.255",
    "127.000.0.1",
    "::1",
    "host.test",
    "192.0.2.256",
  ]) {
    assert.throws(() => validateIec104Config({ ...cloneDefaults(), bind_ip }));
  }

  for (const port of [0, 65536, NaN, 1.5]) {
    assert.throws(() => validateIec104Config({ ...cloneDefaults(), port }));
  }

  for (const max_connections of [0, 65, NaN, 2.5]) {
    assert.throws(() =>
      validateIec104Config({ ...cloneDefaults(), max_connections }),
    );
  }

  for (const ca of [0, 65535, NaN, 1.5]) {
    const cfg = cloneDefaults();
    cfg.points.single.ca = ca;
    assert.throws(() => validateIec104Config(cfg));
  }

  for (const ioa of [0, 16777216, NaN, 1.5]) {
    const cfg = cloneDefaults();
    cfg.points.measured.ioa = ioa;
    assert.throws(() => validateIec104Config(cfg));
  }

  const duplicate = cloneDefaults();
  duplicate.points.command = { ca: 1, ioa: 1 };
  assert.throws(() => validateIec104Config(duplicate));

  for (const value of [Number.NaN, Number.POSITIVE_INFINITY, FLOAT32_MAX * 2]) {
    const cfg = cloneDefaults();
    cfg.points.measured.value = value;
    assert.throws(() => validateIec104Config(cfg));
  }
});

test("IEC 104 shape checks, comparison, description, and bundled case labels work", () => {
  assert.equal(isIec104Config(iec104Defaults), true);
  assert.equal(isIec104Config({ ...iec104Defaults, extra: true }), false);
  const badCommand = {
    ...cloneDefaults(),
    points: {
      ...cloneDefaults().points,
      command: { ca: 2, ioa: 1, value: false },
    },
  };
  assert.equal(isIec104Config(badCommand), false);

  assert.equal(sameIec104Config(iec104Defaults, cloneDefaults()), true);
  const changed = cloneDefaults();
  changed.points.single.value = true;
  assert.equal(sameIec104Config(iec104Defaults, changed), false);

  const summary = iec104StartupDescription(iec104Defaults);
  assert.match(summary, /TCP 0\.0\.0\.0:2404/);
  assert.match(summary, /最多 16 个连接/);
  assert.match(summary, /CA 1\/IOA 1=false/);
  assert.match(summary, /CA 1\/IOA 100=12\.5/);
  assert.match(summary, /CA 2\/IOA 1/);

  for (const key of ["CONNECT", "GI", "READ", "COMMAND", "ALL"]) {
    const label = iec104CaseLabels[key];
    assert.ok(label && label !== "说明暂不可用", `missing label for ${key}`);
  }
});

test("parseMeasuredValue parses finite decimal/scientific strings and rejects incomplete or non-decimal input", () => {
  assert.equal(parseMeasuredValue("12.5"), 12.5);
  assert.equal(parseMeasuredValue(" -0.25 "), -0.25);
  assert.equal(parseMeasuredValue("0."), 0);
  assert.equal(parseMeasuredValue("12."), 12);
  assert.equal(parseMeasuredValue(".5"), 0.5);
  assert.equal(parseMeasuredValue("1e-5"), 1e-5);
  assert.equal(parseMeasuredValue("-3.4e38"), -3.4e38);
  assert.equal(parseMeasuredValue("+42"), 42);

  for (const invalid of [
    "",
    "   ",
    "-",
    "+",
    ".",
    "1e",
    "1e-",
    "1e+",
    "1e500",
    "Infinity",
    "-Infinity",
    "NaN",
    "0x10",
    "0b101",
    "12.3.4",
    "abc",
  ]) {
    assert.ok(
      Number.isNaN(parseMeasuredValue(invalid)),
      `expected NaN for ${JSON.stringify(invalid)}`,
    );
  }
});
