import { test } from "node:test";
import assert from "node:assert/strict";
import {
  ftpCaseLabels,
  ftpDefaults,
  ftpDescription,
  isFtpConfig,
  sameFtpConfig,
  validateFtpConfig,
  validBanner,
  validCredential,
} from "../ftp-config.ts";

test("defaults and valid writable/masquerade configs pass strict shape and validation checks", () => {
  assert.equal(isFtpConfig(ftpDefaults), true);
  assert.doesNotThrow(() => validateFtpConfig(ftpDefaults));

  const customConfig = {
    ...ftpDefaults,
    port: 2121,
    passive_port_start: 21200,
    passive_port_end: 21215,
    masquerade_address: "198.51.100.10",
    banner: "Custom Lab FTP ready.",
    anonymous_enabled: false,
    allow_write: true,
    username: "tester",
    password: "super-secret-ftp-password",
    max_file_bytes: 16384,
    max_connections: 16,
  };
  assert.equal(isFtpConfig(customConfig), true);
  assert.doesNotThrow(() => validateFtpConfig(customConfig));
  assert.equal(sameFtpConfig(ftpDefaults, { ...ftpDefaults }), true);
  assert.equal(sameFtpConfig(ftpDefaults, customConfig), false);
  assert.match(ftpDescription(ftpDefaults), /:21\b/);
  assert.doesNotMatch(ftpDescription(customConfig), /super-secret-ftp-password/);
  assert.equal(validBanner("Lab FTP ready."), true);
  assert.equal(validCredential("lab_ftp-1!"), true);
});

test("invalid fields, extra properties, overlapping ports and reserved username are rejected", () => {
  assert.equal(isFtpConfig({ ...ftpDefaults, extra: true }), false);

  for (const invalid of [
    { ...ftpDefaults, bind_ip: "224.0.0.1" },
    { ...ftpDefaults, bind_ip: "255.255.255.255" },
    { ...ftpDefaults, bind_ip: "not-an-ip" },
    { ...ftpDefaults, port: 0 },
    { ...ftpDefaults, port: 70000 },
    { ...ftpDefaults, port: 21105 },
    { ...ftpDefaults, passive_port_start: 1023 },
    { ...ftpDefaults, passive_port_end: 21099 },
    { ...ftpDefaults, passive_port_end: 21164 },
    { ...ftpDefaults, masquerade_address: "0.0.0.0" },
    { ...ftpDefaults, masquerade_address: "224.0.0.1" },
    { ...ftpDefaults, masquerade_address: "255.255.255.255" },
    { ...ftpDefaults, masquerade_address: "bad-ip" },
    { ...ftpDefaults, banner: "" },
    { ...ftpDefaults, banner: "   " },
    { ...ftpDefaults, banner: "line1\r\nline2" },
    { ...ftpDefaults, banner: "A".repeat(129) },
    { ...ftpDefaults, username: "" },
    { ...ftpDefaults, username: "anonymous" },
    { ...ftpDefaults, username: "ANONYMOUS" },
    { ...ftpDefaults, username: "has space" },
    { ...ftpDefaults, password: "" },
    { ...ftpDefaults, password: "has\tcontrol" },
    { ...ftpDefaults, max_file_bytes: 512 },
    { ...ftpDefaults, max_file_bytes: 1048577 },
    { ...ftpDefaults, max_connections: 0 },
    { ...ftpDefaults, max_connections: 129 },
  ]) {
    assert.throws(() => validateFtpConfig(invalid));
  }
});

test("case labels resolve from the bundled guidance catalog", () => {
  for (const key of [
    "BANNER_LOGIN",
    "LIST_RETR",
    "PASV_DATA",
    "AUTH_REJECT",
    "WRITE_ROUNDTRIP",
    "ALL",
  ]) {
    const label = ftpCaseLabels[key];
    assert.ok(label && label !== "说明暂不可用", `missing label for ${key}`);
  }
});
