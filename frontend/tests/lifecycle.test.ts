import assert from "node:assert/strict";
import { test } from "node:test";
import { lifecycleOutcome } from "../src/shared/lifecycle.ts";

test("acceptance cannot reuse a stale or unrelated operation result", () => {
  const previous = { kind: "start", success: true, operation_id: "old" };
  const pending = { kind: "start", previous: "old", session: "one" };
  assert.equal(lifecycleOutcome(pending, null, "one"), null);
  assert.equal(lifecycleOutcome(pending, previous, "one"), null);
  assert.equal(lifecycleOutcome(pending, previous, "two")?.kind, "error");
  const fresh = { ...previous, operation_id: "new" };
  assert.equal(
    lifecycleOutcome(pending, { ...fresh, kind: "stop" }, "one")?.kind,
    "error",
  );
  assert.equal(lifecycleOutcome(pending, fresh, "one")?.kind, "success");
  assert.equal(
    lifecycleOutcome(pending, { ...fresh, success: false }, "one")?.kind,
    "error",
  );
});
