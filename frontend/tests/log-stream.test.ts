import assert from "node:assert/strict";
import { test } from "node:test";
import {
  BOTTOM_THRESHOLD_PX,
  isNearBottom,
  visibleLinesAfterClear,
} from "../src/shared/log-stream.ts";

test("isNearBottom treats unscrollable or near-bottom containers as pinned", () => {
  assert.equal(
    isNearBottom({ scrollHeight: 200, scrollTop: 0, clientHeight: 240 }),
    true,
  );
  assert.equal(
    isNearBottom({ scrollHeight: 500, scrollTop: 260, clientHeight: 240 }),
    true,
  );
  assert.equal(
    isNearBottom({
      scrollHeight: 500,
      scrollTop: 500 - 240 - BOTTOM_THRESHOLD_PX,
      clientHeight: 240,
    }),
    true,
  );
  assert.equal(
    isNearBottom({
      scrollHeight: 500,
      scrollTop: 500 - 240 - BOTTOM_THRESHOLD_PX - 1,
      clientHeight: 240,
    }),
    false,
  );
});

test("visibleLinesAfterClear filters old lines across growing and sliding windows", () => {
  const initial = ["t1 a", "t2 b", "t3 c"];
  assert.deepEqual(visibleLinesAfterClear(initial, null), initial);
  assert.deepEqual(visibleLinesAfterClear(initial, initial), []);
  assert.deepEqual(visibleLinesAfterClear([...initial, "t4 d", "t5 e"], initial), [
    "t4 d",
    "t5 e",
  ]);
  // Sliding window drops earliest lines while keeping tail overlap.
  assert.deepEqual(visibleLinesAfterClear(["t2 b", "t3 c", "t4 d"], initial), [
    "t4 d",
  ]);
  // Completely replaced window shows all new lines.
  assert.deepEqual(visibleLinesAfterClear(["t6 f", "t7 g", "t8 h"], initial), [
    "t6 f",
    "t7 g",
    "t8 h",
  ]);
});
