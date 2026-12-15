import assert from "node:assert/strict";

export async function checkPeerLayout(page, width) {
  const panels = page.locator(".bfd-peer-grid:visible > section");
  await panels.nth(1).waitFor();
  const [a, b] = await panels.evaluateAll((nodes) =>
    nodes.map((n) => [n.offsetLeft, n.offsetTop]),
  );
  assert.ok(
    width === 1440
      ? a[0] < b[0] && a[1] === b[1]
      : a[0] === b[0] && a[1] < b[1],
  );
}
