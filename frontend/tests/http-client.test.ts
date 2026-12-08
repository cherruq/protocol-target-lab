import assert from "node:assert/strict";
import { test } from "node:test";
import { clearCredentials, initialForm, isRetainedRun, submitOrRecover, validateForm, type Run } from "../src/http-client.ts";

const form = { ...initialForm, url: "http://127.0.0.1:8080/test" };
const receipt = { request_id: "request", session_id: "session", run_id: "run",
  durability_unconfirmed: true, run_available: false };
const limits = { methods: ["GET"], url_bytes: 8192, body_bytes: 262144, header_count: 64,
  header_bytes: 16384, max_count: 100, max_interval_ms: 60000,
  max_timeout_ms: 120000, submission_bytes: 2097152 };

test("lost submission reply recovers only the original receipt", async () => {
  const calls: [string, string | undefined][] = [];
  const result = await submitOrRecover(form, "session", "request", async <T>(path: string, method?: string) => {
    calls.push([path, method]);
    if (method === "POST") throw new TypeError("reply lost");
    return receipt as T;
  });
  assert.equal(result, receipt);
  assert.deepEqual(calls, [
    ["/api/clients/http-client/runs", "POST"], ["/api/clients/http-client/submissions/request", undefined],
  ]);
});

test("unknown receipt or replacement session does not retry the POST", async () => {
  let count = 0;
  await assert.rejects(submitOrRecover(form, "session", "request", async <T>(_path: string, method?: string) => {
    if (method === "POST") {
      count++;
      throw new TypeError("reply lost");
    }
    return { ...receipt, session_id: "replacement" } as T;
  }), /受理结果不确定.*request/);
  assert.equal(count, 1);
});

test("a different run or management session cannot stand in for an accepted result", () => {
  const run: Run = { ...receipt, status: "running", count: 1, started: 0, received: 0,
    failed: 0, in_flight: false, attempts: [], last: null };
  assert.equal(isRetainedRun(receipt, { session_id: "session", current: run }), true);
  assert.equal(isRetainedRun(receipt, { session_id: "session", current: { ...run, run_id: "next" } }), false);
  assert.equal(isRetainedRun(receipt, { session_id: "restart", current: run }), false);
});

test("target URL needs an explicit HTTP authority and unambiguous syntax", () => {
  for (const url of ["http:localhost/path", "http:/localhost/path", "http:/localhost/path://name", "http:///localhost/path",
    "http://local\thost/path", "http://localhost/a b", "http://localhost\\path",
    "http://@localhost/path", "http://localhost/path#"]) {
    assert.match(validateForm({ ...form, url }, limits, "session", "request"), /URL/, url);
  }
  for (const url of ["HTTP://localhost", "https://[::1]:8443/a%20b?user=a@b"]) {
    assert.equal(validateForm({ ...form, url }, limits, "session", "request"), "", url);
  }
});

test("body limit uses decoded UTF-8 bytes and allows JSON escaping within the API limit", () => {
  assert.equal(validateForm({ ...form, body: "\u0001".repeat(262144) }, limits, "session", "request"), "");
  assert.match(validateForm({ ...form, body: "汉".repeat(100000) }, limits, "session", "request"), /正文/);
  assert.match(validateForm({ ...form, timeout_ms: 120001 }, limits, "session", "request"), /超时/);
});

test("clearing a sent form cannot mutate the submitted request or remove other headers", () => {
  const input = { ...form, headers: [
    { name: "aUtHoRiZaTiOn", value: "secret" }, { name: "Content-Type", value: "application/json" },
  ] };
  const cleared = clearCredentials(input);
  assert.equal(input.headers[0].value, "secret");
  assert.deepEqual(cleared.headers.map(header => header.value), ["", "application/json"]);
});
