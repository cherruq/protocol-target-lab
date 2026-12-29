import assert from "node:assert/strict";
import test from "node:test";
import {
  isMailConfig,
  mailDescription,
  normalizeTlsToggle,
  validateMailConfig,
  type MailConfig,
  type MailSpec,
} from "../../common/mail-config.ts";

const imapSpec: MailSpec = {
  roleId: "imap_server",
  displayName: "IMAP Server",
  profile: "imap",
  rfcLabel: "RFC 3501 IMAP4rev1",
  scheme: "imap",
  tlsScheme: "imaps",
  starttlsCommand: "STARTTLS",
  defaultPort: 143,
  defaultTlsPort: 993,
  path: "imap",
  overviewGuideId: "imap_server.overview",
  verificationGuideId: "imap_server.verification",
  caseLabels: {},
};

const baseImapConfig: MailConfig = {
  bind_ip: "0.0.0.0",
  port: 143,
  tls_enabled: true,
  tls_port: 993,
  username: "labmail",
  password: "secret-imap-password",
  allow_mailbox_write: false,
  max_connections: 32,
};

test("imap_server validates ports, credentials, and TLS separation", () => {
  assert.equal(isMailConfig(baseImapConfig), true);
  assert.doesNotThrow(() => validateMailConfig(baseImapConfig));
  assert.equal(isMailConfig({ ...baseImapConfig, extra: 1 }), false);
  assert.throws(
    () =>
      validateMailConfig({
        ...baseImapConfig,
        tls_enabled: true,
        port: 11143,
        tls_port: 11143,
      }),
    Error,
  );
  for (const badUser of [".", "..", "-user", ".hidden"]) {
    assert.throws(
      () => validateMailConfig({ ...baseImapConfig, username: badUser }),
      Error,
    );
  }
  assert.doesNotThrow(() =>
    validateMailConfig({
      ...baseImapConfig,
      tls_enabled: false,
      port: 11143,
      tls_port: 11143,
    }),
  );
});

test("imap_server normalizes fallback tls_port and redacts password in description", () => {
  const broken = { ...baseImapConfig, tls_enabled: true, tls_port: 0 };
  const toggledOff = normalizeTlsToggle(broken, false, 993);
  assert.equal(toggledOff.tls_port, 993);
  assert.doesNotThrow(() => validateMailConfig(toggledOff));

  const desc = mailDescription(imapSpec, baseImapConfig);
  assert.ok(desc.includes("STARTTLS + IMAPS :993"));
  assert.ok(!desc.includes("secret-imap-password"));
});
