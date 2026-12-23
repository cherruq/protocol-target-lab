import assert from "node:assert/strict";

export async function editDraft(page) {
  await page.getByLabel("目标 URL").fill("http://127.0.0.1:18090/ok");
}

export async function checkDraft(page) {
  assert.equal(
    await page.getByLabel("目标 URL").inputValue(),
    "http://127.0.0.1:18090/ok",
  );
}
