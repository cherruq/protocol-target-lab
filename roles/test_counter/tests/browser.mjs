import assert from "node:assert/strict";
import { writeFileSync } from "node:fs";

export function prepare(cli, path) {
  const help = cli("describe", "test_counter");
  function invoke(op) {
    writeFileSync(path, JSON.stringify(help.requests[op]));
    return cli("invoke", "test_counter", "--input", path).data;
  }
  assert.equal(invoke("add"), 3);
  return invoke;
}

export async function checkSharedState(page, invoke) {
  await page.getByText("Read total", { exact: true }).click();
  await page.locator("output").getByText("3", { exact: true }).waitFor();
  await page.getByText("Add three").click();
  await page.locator("output").getByText("6", { exact: true }).waitFor();
  assert.equal(invoke("total"), 6);
}

export async function checkSecondPage(second, base) {
  await second.goto(base + "/?role_id=test_counter");
  await second
    .getByText("Read total", { exact: true })
    .click({ timeout: 5000 });
  await second
    .locator("output")
    .getByText("6", { exact: true })
    .waitFor({ timeout: 5000 });
}
