import { test } from "node:test";
import assert from "node:assert/strict";
import {
  bannerByteLength,
  isTelnetConfig,
  sameTelnetConfig,
  telnetCaseLabels,
  telnetDefaults,
  telnetDescription,
  validateTelnetConfig,
} from "../telnet-config.ts";

test("defaults and valid boundary configs pass strict shape and validation checks", () => {
  assert.equal(isTelnetConfig(telnetDefaults), true);
  assert.doesNotThrow(() => validateTelnetConfig(telnetDefaults));

  const boundary = {
    bind_ip: "127.0.0.1",
    port: 65535,
    banner: "é".repeat(128),
    max_connections: 1,
    max_line_bytes: 64,
  };
  assert.equal(bannerByteLength(boundary.banner), 256);
  assert.equal(isTelnetConfig(boundary), true);
  assert.doesNotThrow(() => validateTelnetConfig(boundary));
  assert.equal(sameTelnetConfig(telnetDefaults, { ...telnetDefaults }), true);
  assert.equal(sameTelnetConfig(telnetDefaults, boundary), false);
  assert.match(telnetDescription(telnetDefaults), /2323/);
  assert.match(telnetDescription(boundary), /65535/);
});

test("invalid fields, extra properties, control characters, and overlong UTF-8 banners are rejected", () => {
  assert.equal(isTelnetConfig({ ...telnetDefaults, extra: true }), false);

  for (const invalid of [
    { ...telnetDefaults, bind_ip: "224.0.0.1" },
    { ...telnetDefaults, bind_ip: "255.255.255.255" },
    { ...telnetDefaults, bind_ip: "not-an-ip" },
    { ...telnetDefaults, port: 0 },
    { ...telnetDefaults, port: 65536 },
    { ...telnetDefaults, banner: "" },
    { ...telnetDefaults, banner: "é".repeat(129) },
    { ...telnetDefaults, banner: "界".repeat(86) },
    { ...telnetDefaults, banner: "a\nb" },
    { ...telnetDefaults, banner: "a\rb" },
    { ...telnetDefaults, banner: "a\tb" },
    { ...telnetDefaults, banner: "a\0b" },
    { ...telnetDefaults, banner: "a\x7fb" },
    { ...telnetDefaults, max_connections: 0 },
    { ...telnetDefaults, max_connections: 129 },
    { ...telnetDefaults, max_line_bytes: 63 },
    { ...telnetDefaults, max_line_bytes: 65537 },
  ]) {
    assert.throws(() => validateTelnetConfig(invalid));
  }
});

test("case labels resolve from the bundled guidance catalog", () => {
  for (const key of ["CONNECT", "ECHO", "OPTIONS", "UNKNOWN_OPTION", "ALL"]) {
    const label = telnetCaseLabels[key];
    assert.ok(label && label !== "说明暂不可用", `missing label for ${key}`);
  }
});
