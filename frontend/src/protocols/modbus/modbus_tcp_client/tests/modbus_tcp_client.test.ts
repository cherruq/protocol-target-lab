import assert from "node:assert/strict";
import { test } from "node:test";
import {
  formatValues,
  initialForm,
  normalizeWriteValueForFunction,
  prepareOutgoingForm,
  validateForm,
} from "../modbus_tcp_client.ts";

test("modbus_tcp_client accepts valid read and write forms", () => {
  assert.equal(validateForm(initialForm), null);
  assert.equal(
    validateForm({
      ...initialForm,
      function_code: "fc05_write_single_coil",
      write_value: true,
    }),
    null,
  );
  assert.equal(
    validateForm({
      ...initialForm,
      function_code: "fc06_write_single_register",
      write_value: 1234,
    }),
    null,
  );
  assert.equal(formatValues([true, false]), "[ON, OFF]");
  assert.equal(formatValues([100, 200]), "[100, 200]");
  assert.equal(normalizeWriteValueForFunction("fc05_write_single_coil", 1), true);
  assert.equal(
    normalizeWriteValueForFunction("fc06_write_single_register", false),
    0,
  );
});

test("modbus_tcp_client rejects out-of-range and mismatched inputs", () => {
  for (const bad of [
    { ...initialForm, host: "" },
    { ...initialForm, host: "0.0.0.0" },
    { ...initialForm, host: "http://127.0.0.1" },
    { ...initialForm, port: 0 },
    { ...initialForm, port: 65536 },
    { ...initialForm, unit_id: 0 },
    { ...initialForm, unit_id: 248 },
    { ...initialForm, address: 65530, quantity: 10 },
    { ...initialForm, quantity: 126 },
    { ...initialForm, timeout_ms: 100 },
    { ...initialForm, timeout_ms: 16000 },
    { ...initialForm, count: 0 },
    { ...initialForm, count: 101 },
    { ...initialForm, interval_ms: -1 },
    { ...initialForm, interval_ms: 5001 },
    {
      ...initialForm,
      function_code: "fc05_write_single_coil" as const,
      write_value: 1,
    },
    {
      ...initialForm,
      function_code: "fc06_write_single_register" as const,
      write_value: true,
    },
    {
      ...initialForm,
      function_code: "fc06_write_single_register" as const,
      write_value: Number.NaN,
    },
  ]) {
    assert.notEqual(validateForm(bad), null);
  }
});

test("prepareOutgoingForm preserves blank/NaN write_value on FC06 so validation fails fast", () => {
  const blankFc06 = {
    ...initialForm,
    function_code: "fc06_write_single_register" as const,
    write_value: Number.NaN,
  };
  const outgoing = prepareOutgoingForm(blankFc06, false);
  assert.ok(Number.isNaN(outgoing.write_value));
  assert.equal(
    validateForm(outgoing),
    "FC06 写单个寄存器的写入值必须是 0 到 65535 之间的整数。",
  );

  // Unused NaN write_value on a read function is still normalized safely.
  const readWithStaleNan = {
    ...initialForm,
    function_code: "fc03_read_holding_registers" as const,
    write_value: Number.NaN,
  };
  const readOutgoing = prepareOutgoingForm(readWithStaleNan, false);
  assert.equal(readOutgoing.write_value, 0);
  assert.equal(validateForm(readOutgoing), null);
});
