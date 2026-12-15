import assert from "node:assert/strict";

export async function editDraft(page, cli) {
  // Changing a draft must not change the published endpoint. Saving it
  // while stopped must update both the Web and CLI connection views.
  await page.locator("#http-port").fill("18999");
  await page.locator("#http-tls").check();
  assert.match(
    await page.locator(".endpoint code").first().innerText(),
    /:18090$/,
  );
  let blockCatalog = true;
  await page.route("**/api/protocols", (route) =>
    blockCatalog ? route.abort() : route.continue(),
  );
  await page.getByRole("button", { name: "保存配置" }).click();
  await page.getByText(/无法同步角色目录/).waitFor();
  assert.equal(await page.locator("#http-port").inputValue(), "18999");
  blockCatalog = false;
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await page
    .locator(".connection-content")
    .getByText("https://<target-ip>:18999", { exact: true })
    .waitFor();
  assert.equal(
    cli("describe", "http_server").connection.base_url,
    "https://<target-ip>:18999",
  );
  await page.locator("#http-response-length").fill("407");
}

export async function checkDraft(page) {
  assert.equal(await page.locator("#http-response-length").inputValue(), "407");
}
