import { test } from "node:test";
import assert from "node:assert/strict";
import {
  isSmtpConfig,
  sameSmtpConfig,
  smtpCaseLabels,
  smtpDefaults,
  smtpDescription,
  validateSmtpConfig,
  validCredential,
  validHostname,
} from "../smtp-config.ts";

test("defaults and valid auth/starttls/mode configs pass strict shape and validation checks", () => {
  assert.equal(isSmtpConfig(smtpDefaults), true);
  assert.doesNotThrow(() => validateSmtpConfig(smtpDefaults));

  const authConfig = {
    ...smtpDefaults,
    port: 2525,
    hostname: "mx1.protocol-target-lab.test",
    starttls_enabled: true,
    auth_mode: "required" as const,
    username: "tester",
    password: "super-secret-password",
    response_mode: "reject_rcpt" as const,
  };
  assert.equal(isSmtpConfig(authConfig), true);
  assert.doesNotThrow(() => validateSmtpConfig(authConfig));
  assert.equal(sameSmtpConfig(smtpDefaults, { ...smtpDefaults }), true);
  assert.equal(sameSmtpConfig(smtpDefaults, authConfig), false);
  assert.match(smtpDescription(smtpDefaults), /:25\b/);
  assert.doesNotMatch(smtpDescription(authConfig), /super-secret-password/);
  assert.equal(validHostname("mail.example.test"), true);
  assert.equal(validCredential("lab_user-1!"), true);
});

test("invalid fields, extra properties, bad hostnames and credentials are rejected", () => {
  assert.equal(isSmtpConfig({ ...smtpDefaults, extra: true }), false);

  for (const invalid of [
    { ...smtpDefaults, bind_ip: "224.0.0.1" },
    { ...smtpDefaults, bind_ip: "255.255.255.255" },
    { ...smtpDefaults, bind_ip: "not-an-ip" },
    { ...smtpDefaults, port: 0 },
    { ...smtpDefaults, port: 70000 },
    { ...smtpDefaults, hostname: "" },
    { ...smtpDefaults, hostname: "-bad.test" },
    { ...smtpDefaults, hostname: "bad..test" },
    { ...smtpDefaults, hostname: "bad host" },
    { ...smtpDefaults, username: "" },
    { ...smtpDefaults, username: "has space" },
    { ...smtpDefaults, password: "" },
    { ...smtpDefaults, password: "has\tcontrol" },
    { ...smtpDefaults, max_message_bytes: 512 },
    { ...smtpDefaults, max_message_bytes: 1048577 },
    { ...smtpDefaults, max_connections: 0 },
    { ...smtpDefaults, max_connections: 129 },
  ]) {
    assert.throws(() => validateSmtpConfig(invalid));
  }
});

test("case labels resolve from the bundled guidance catalog", () => {
  for (const key of ["EHLO", "MAIL_FLOW", "STARTTLS", "AUTH", "LIMITS", "ALL"]) {
    const label = smtpCaseLabels[key];
    assert.ok(label && label !== "说明暂不可用", `missing label for ${key}`);
  }
});
