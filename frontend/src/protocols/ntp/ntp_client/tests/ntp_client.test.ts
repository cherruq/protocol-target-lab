import assert from "node:assert/strict";
import test from "node:test";
import {
  formatAttemptLine,
  initialFormFor,
  prepareOutgoingForm,
  validateForm,
  type NtpClientSpec,
} from "../../common/ntp-client.ts";

const ntpSpec: NtpClientSpec = {
  displayName: "NTP Client",
  profile: "ntp",
  rfcLabel: "RFC 5905 NTPv4",
  allowedVersions: [2, 3, 4],
  defaultVersion: 4,
  defaultPort: 123,
  requestHeading: "NTP 时间查询",
  subtitle: "ntplib 0.4.0",
};

const sntpSpec: NtpClientSpec = {
  ...ntpSpec,
  displayName: "SNTP Client",
  profile: "sntp",
  rfcLabel: "RFC 4330 SNTPv4",
  allowedVersions: [3, 4],
};

test("ntp and sntp client form validation enforces bounds and fails fast on NaN", () => {
  const base = initialFormFor(ntpSpec);
  assert.equal(validateForm(base, ntpSpec), null);
  assert.equal(validateForm({ ...base, version: 2 }, ntpSpec), null);
  assert.notEqual(validateForm({ ...base, version: 2 }, sntpSpec), null);
  assert.equal(validateForm({ ...base, version: 3 }, sntpSpec), null);

  assert.equal(prepareOutgoingForm({ ...base, count: 5 }, false).count, 1);
  assert.equal(prepareOutgoingForm({ ...base, count: 5 }, true).count, 5);

  for (const bad of [
    { ...base, host: "" },
    { ...base, host: "0.0.0.0" },
    { ...base, host: " 127.0.0.1 " },
    { ...base, port: 0 },
    { ...base, port: Number.NaN },
    { ...base, version: 5 },
    { ...base, timeout_ms: 100 },
    { ...base, timeout_ms: Number.NaN },
    { ...base, count: 0 },
    { ...base, count: 101 },
    { ...base, interval_ms: -1 },
    { ...base, interval_ms: 5001 },
  ]) {
    assert.notEqual(validateForm(bad, ntpSpec), null);
  }

  const line = formatAttemptLine({
    number: 1,
    responded: true,
    version: 4,
    mode: 4,
    stratum: 2,
    leap: 0,
    ref_id: "127.127.1.1",
    offset_ms: 0.125,
    delay_ms: 0.25,
    root_delay_ms: 0,
    root_dispersion_ms: 0.01,
    tx_timestamp: "2026-12-29T03:00:00.000000Z",
    elapsed_ms: 2,
    error: null,
  });
  assert.match(line, /stratum=2/);
  assert.match(line, /ref=127\.127\.1\.1/);
  assert.match(line, /offset=0\.125 ms/);
});
