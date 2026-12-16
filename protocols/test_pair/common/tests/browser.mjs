import assert from "node:assert/strict";
const { chromium } = await import(process.env.PLAYWRIGHT_MODULE || "playwright-core");
const browser = await chromium.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome" });
try {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  page.setDefaultTimeout(10000);
  await page.goto(process.argv[2]);
  async function open(name) {
    await page.getByRole("navigation").getByRole("button", { name }).click();
    await page.getByRole("heading", { name, level: 1 }).waitFor();
  }
  for (const [name, value] of [["Pair Client", "17"], ["Pair Server", "29"]]) {
    await open(name);
    await page.getByRole("spinbutton", { name: "Value", exact: true }).fill(value);
    await page.getByRole("button", { name: "start", exact: true }).click();
    await page.locator("output:visible").filter({ hasText: "container_id" }).waitFor();
  }
  await open("Pair Client");
  assert.equal(await page.getByRole("spinbutton", { name: "Value", exact: true }).inputValue(), "17");
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
