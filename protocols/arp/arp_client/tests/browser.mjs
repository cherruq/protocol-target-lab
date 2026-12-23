import assert from "node:assert/strict";

export async function editDraft(page) {
  await page.getByLabel("目标 IP", { exact: true }).fill("198.18.9.20");
}

export async function checkDraft(page) {
  assert.equal(
    await page.getByLabel("目标 IP", { exact: true }).inputValue(),
    "198.18.9.20",
  );
}
