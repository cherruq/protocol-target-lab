import assert from "node:assert/strict";
import test from "node:test";
import {
  isMailConfig,
  mailDescription,
  normalizeTlsToggle,
  sameMailConfig,
  validateMailConfig,
  type MailConfig,
  type MailSpec,
} from "../../common/mail-config.ts";

const popSpec: MailSpec = {
  roleId: "pop_server",
  displayName: "POP3 Server",
  profile: "pop3",
  rfcLabel: "RFC 1939 POP3",
  scheme: "pop3",
  tlsScheme: "pop3s",
  starttlsCommand: "STLS",
  defaultPort: 110,
  defaultTlsPort: 995,
  path: "pop3",
  overviewGuideId: "pop_server.overview",
  verificationGuideId: "pop_server.verification",
  caseLabels: {},
};

const basePopConfig: MailConfig = {
  bind_ip: "0.0.0.0",
  port: 110,
  tls_enabled: false,
  tls_port: 995,
  username: "labmail",
  password: "secret-pop-password",
  allow_mailbox_write: false,
  max_connections: 32,
};

test("pop_server validates strict config and throws Error on invalid input", () => {
  assert.equal(isMailConfig(basePopConfig), true);
  assert.doesNotThrow(() => validateMailConfig(basePopConfig));
  assert.doesNotThrow(() =>
    validateMailConfig({
      ...basePopConfig,
      port: 11110,
      tls_enabled: true,
      tls_port: 11995,
      allow_mailbox_write: true,
      max_connections: 64,
    }),
  );

  for (const invalid of [
    { ...basePopConfig, bind_ip: "224.0.0.1" },
    { ...basePopConfig, bind_ip: "255.255.255.255" },
    { ...basePopConfig, port: 0 },
    { ...basePopConfig, port: Number.NaN },
    { ...basePopConfig, tls_port: 70000 },
    { ...basePopConfig, tls_enabled: true, port: 11110, tls_port: 11110 },
    { ...basePopConfig, username: "." },
    { ...basePopConfig, username: ".." },
    { ...basePopConfig, username: "-user" },
    { ...basePopConfig, username: ".hidden" },
    { ...basePopConfig, username: "bad:user" },
    { ...basePopConfig, password: "bad:pass" },
    { ...basePopConfig, password: "bad pass" },
    { ...basePopConfig, max_connections: 0 },
    { ...basePopConfig, max_connections: 129 },
  ]) {
    assert.throws(() => validateMailConfig(invalid), Error);
  }
});

test("pop_server normalizes invalid inactive tls_port when toggling TLS off and hides password", () => {
  const brokenTls = { ...basePopConfig, tls_enabled: true, tls_port: Number.NaN };
  const toggledOff = normalizeTlsToggle(brokenTls, false, 995, 11995);
  assert.equal(toggledOff.tls_enabled, false);
  assert.equal(toggledOff.tls_port, 11995);
  assert.doesNotThrow(() => validateMailConfig(toggledOff));

  const desc = mailDescription(popSpec, basePopConfig);
  assert.ok(!desc.includes("secret-pop-password"));
  assert.equal(sameMailConfig(basePopConfig, { ...basePopConfig }), true);
  assert.equal(
    sameMailConfig(basePopConfig, { ...basePopConfig, allow_mailbox_write: true }),
    false,
  );
});
