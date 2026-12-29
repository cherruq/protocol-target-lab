import assert from "node:assert/strict";
import { test } from "node:test";
import {
  isModbusServerConfig,
  parseSeedRegisters,
  sameModbusServerConfig,
  validateModbusServerConfig,
  type ModbusServerConfig,
} from "../../common/modbus-config.ts";

function baseConfig(
  overrides: Partial<ModbusServerConfig> = {},
): ModbusServerConfig {
  return {
    bind_ip: "0.0.0.0",
    port: 502,
    unit_id: 1,
    allow_write: false,
    holding_register_seed: [100, 200, 300, 400],
    max_connections: 32,
    response_mode: "normal",
    ...overrides,
  };
}

test("modbus server config accepts valid defaults and updates", () => {
  const cfg = baseConfig({
    unit_id: 247,
    max_connections: 100,
    allow_write: true,
  });
  assert.equal(isModbusServerConfig(cfg), true);
  assert.doesNotThrow(() => validateModbusServerConfig(cfg));
  assert.equal(
    sameModbusServerConfig(cfg, {
      ...cfg,
      holding_register_seed: [100, 200, 300, 400],
    }),
    true,
  );
  assert.deepEqual(parseSeedRegisters("10, 20, 30"), [10, 20, 30]);
});

test("modbus server config rejects out-of-range ports, unit_id, connections, bind_ip, and seed", () => {
  for (const bad of [
    baseConfig({ bind_ip: "224.0.0.1" }),
    baseConfig({ bind_ip: "255.255.255.255" }),
    baseConfig({ port: 0 }),
    baseConfig({ port: 65536 }),
    baseConfig({ unit_id: 0 }),
    baseConfig({ unit_id: 248 }),
    baseConfig({ max_connections: 0 }),
    baseConfig({ max_connections: 101 }),
    baseConfig({ holding_register_seed: [] }),
    baseConfig({ holding_register_seed: new Array(17).fill(1) }),
    baseConfig({ holding_register_seed: [70000] }),
    baseConfig({ holding_register_seed: parseSeedRegisters("10, abc") }),
  ]) {
    assert.throws(() => validateModbusServerConfig(bad));
  }
});
