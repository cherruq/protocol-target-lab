import assert from "node:assert/strict";
import { test } from "node:test";
import {
  defaults,
  isHttpConfig,
  sameGeneratedConfig,
  validateConfig,
} from "../config.ts";

test("the current HTTP shape is strict and rejects legacy response bodies", () => {
  assert.equal(isHttpConfig(defaults), true);
  assert.equal(isHttpConfig({ ...defaults, tls_enabled: false }), true);
  for (const value of [
    { bind_ip: "127.0.0.1", port: 18091, response_body: "legacy" },
    { ...defaults, response_body: "legacy" },
    { ...defaults, tls_enabled: undefined },
    { ...defaults, unknown: true },
    { ...defaults, response_mode: "other" },
  ]) {
    assert.equal(isHttpConfig(value), false);
  }
});

test("saved and applied HTTP configurations compare every current field", () => {
  assert.equal(sameGeneratedConfig(defaults, { ...defaults }), true);
  for (const changed of [
    { bind_ip: "127.0.0.1" },
    { port: 18091 },
    { response_length: 65 },
    { response_mode: "random" as const },
    { tls_enabled: true },
  ]) {
    assert.equal(sameGeneratedConfig(defaults, { ...defaults, ...changed }), false);
  }
});

test("HTTP validation accepts boundaries and rejects invalid values", () => {
  assert.doesNotThrow(() => validateConfig({ ...defaults, response_length: 0 }));
  assert.doesNotThrow(() => validateConfig({ ...defaults, response_length: 1048576 }));
  assert.doesNotThrow(() => validateConfig({ ...defaults, port: 65535 }));
  for (const changed of [
    { response_length: -1 },
    { response_length: 0.5 },
    { response_length: 1048577 },
    { response_length: Number.NaN },
    { port: 0 },
    { port: 65536 },
    { port: 1.5 },
  ]) {
    assert.throws(() => validateConfig({ ...defaults, ...changed }));
  }
});
