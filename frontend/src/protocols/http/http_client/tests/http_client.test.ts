import assert from "node:assert/strict";
import { test } from "node:test";
import {
  clearCredentials,
  initialForm,
  splitTarget,
  validateForm,
} from "../http_client.ts";

import { invokeRole, submitRole } from "../../../../framework/role-api.ts";
const form = { ...initialForm, url: "http://127.0.0.1:8080/test" };
const limits = {
  methods: ["GET"],
  url_bytes: 8192,
  body_bytes: 262144,
  header_count: 64,
  header_bytes: 16384,
  max_count: 100,
  max_interval_ms: 60000,
  max_timeout_ms: 120000,
  submission_bytes: 2097152,
};

test("complete target splits into the submit fields without rewriting the path or query", () => {
  assert.deepEqual(splitTarget("https://[::1]:8443/a%2Fb?x=a%20b&x=c"), {
    base_url: "https://[::1]:8443",
    relative_url: "/a%2Fb?x=a%20b&x=c",
  });
  assert.deepEqual(splitTarget("http://localhost?name=x"), {
    base_url: "http://localhost",
    relative_url: "/?name=x",
  });
  assert.equal(splitTarget("http://localhost//other.test/"), null);
  assert.equal(splitTarget("http://user@localhost/a"), null);
});

test("ordinary role invocation reports timeout without a lookup or second request", async () => {
  const originalFetch = globalThis.fetch;
  const originalTimer = globalThis.setTimeout;
  const calls: { path: string; method?: string }[] = [];
  try {
    globalThis.setTimeout = Object.assign(
      (callback: () => void) => originalTimer(callback, 0),
      originalTimer,
    );
    globalThis.fetch = (input, options) => {
      calls.push({ path: String(input), method: options?.method });
      const signal = options?.signal;
      if (!signal) throw new Error("request did not provide an abort signal");
      return new Promise<Response>((_, reject) => {
        signal.addEventListener("abort", () => reject(new Error("aborted")), {
          once: true,
        });
      });
    };
    const path = "/api/roles/http_client/invoke";
    await assert.rejects(invokeRole("http_client", "status"), {
      message: "等待响应超时。",
      code: "timeout",
    });
    assert.deepEqual(calls, [{ path, method: "POST" }]);
  } finally {
    globalThis.fetch = originalFetch;
    globalThis.setTimeout = originalTimer;
  }
});

test("lost submission has no recovery request or retry", async () => {
  const original = globalThis.fetch;
  let count = 0;
  try {
    globalThis.fetch = async () => {
      count++;
      throw new TypeError("reply lost");
    };
    await assert.rejects(submitRole("http_client", "send", form), {
      category: "invocation",
    });
    assert.equal(count, 1);
  } finally {
    globalThis.fetch = original;
  }
});
test("result, acceptance and gateway categories are distinct", async () => {
  const original = globalThis.fetch;
  try {
    globalThis.fetch = async () =>
      Response.json({ kind: "accepted", data: { task_type: "send" } });
    await assert.rejects(invokeRole("http_client", "send"), {
      code: "invalid_reply",
    });
    assert.deepEqual(await submitRole("http_client", "send"), {
      task_type: "send",
    });
    globalThis.fetch = async () =>
      Response.json(
        {
          kind: "error",
          category: "before_dispatch",
          code: "invalid_input",
          message: "invalid",
        },
        { status: 400 },
      );
    await assert.rejects(submitRole("http_client", "send"), {
      category: "before_dispatch",
      code: "invalid_input",
    });
  } finally {
    globalThis.fetch = original;
  }
});

test("target URL needs an explicit HTTP authority and unambiguous syntax", () => {
  for (const url of [
    "http:localhost/path",
    "http:/localhost/path",
    "http:/localhost/path://name",
    "http:///localhost/path",
    "http://local\thost/path",
    "http://localhost/a b",
    "http://localhost\\path",
    "http://@localhost/path",
    "http://localhost/path#",
  ]) {
    assert.match(validateForm({ ...form, url }, limits), /URL/, url);
  }
  for (const url of ["HTTP://localhost", "https://[::1]:8443/a%20b?user=a@b"]) {
    assert.equal(validateForm({ ...form, url }, limits), "", url);
  }
});

test("body limit uses decoded UTF-8 bytes and allows JSON escaping within the API limit", () => {
  assert.equal(
    validateForm({ ...form, body: "\u0001".repeat(262144) }, limits),
    "",
  );
  assert.match(
    validateForm({ ...form, body: "汉".repeat(100000) }, limits),
    /正文/,
  );
  assert.match(validateForm({ ...form, timeout_ms: 120001 }, limits), /超时/);
});

test("clearing a sent form cannot mutate the submitted request or remove other headers", () => {
  const input = {
    ...form,
    headers: [
      { name: "aUtHoRiZaTiOn", value: "secret" },
      { name: "Content-Type", value: "application/json" },
    ],
  };
  const cleared = clearCredentials(input);
  assert.equal(input.headers[0].value, "secret");
  assert.deepEqual(
    cleared.headers.map((header) => header.value),
    ["", "application/json"],
  );
});

test("submission does not follow redirects or treat an opaque gateway failure as rejection", async () => {
  const original = globalThis.fetch;
  try {
    let requests = 0;
    globalThis.fetch = async (_input, options) => {
      requests++;
      assert.equal(options?.redirect, "error");
      return Response.json({ message: "bad gateway" }, { status: 502 });
    };
    await assert.rejects(submitRole("http_client", "send", form), {
      category: "invocation",
      code: "invalid_reply",
    });
    assert.equal(requests, 1);
  } finally {
    globalThis.fetch = original;
  }
});
