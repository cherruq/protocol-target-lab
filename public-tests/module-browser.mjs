import * as counter from "../protocols/counter/test_counter/tests/browser.mjs";
import * as server from "../protocols/http/http_server/tests/browser.mjs";
import * as client from "../protocols/http/http_client/tests/browser.mjs";
import * as arpClient from "../protocols/arp/arp_client/tests/browser.mjs";
import { checkPeerLayout } from "../protocols/bfd/bfd_peer/tests/browser.mjs";
// Run with a feature build of the manager. All state is temporary and Docker is absent.
import { spawn, execFileSync } from "node:child_process";
import { createInterface } from "node:readline";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { once } from "node:events";
import assert from "node:assert/strict";

const { chromium } = await import(
  process.env.PLAYWRIGHT_MODULE || "playwright-core"
);
const root = mkdtempSync(join(tmpdir(), "plab-pages-"));
const binary = resolve(process.argv[2] || "target/debug/protocol-target-lab");
const proc = spawn(binary, ["serve"], {
  env: {
    ...process.env,
    PLAB_DATA_DIR: root,
    PLAB_CONFIG_FILE: join(root, "instances.json"),
    PLAB_ENV_FILE: join(root, "defaults"),
    PLAB_DOCKER_SOCKET: join(root, "absent"),
    PLAB_LISTEN: "127.0.0.1:0",
  },
  stdio: ["ignore", "pipe", "inherit"],
});
let browser;
try {
  const [line] = await once(createInterface({ input: proc.stdout }), "line");
  const base = "http://" + JSON.parse(line).listen;
  function cli(...args) {
    return JSON.parse(
      execFileSync(binary, ["--url", base, ...args], { encoding: "utf8" }),
    ).data;
  }
  const product = JSON.parse(
    readFileSync(new URL("../product.json", import.meta.url), "utf8"),
  );
  const roles = cli("protocols");
  assert.equal(roles.length, product.roles.length + 1);
  const invoke = counter.prepare(cli, join(root, "input.json"));
  browser = await chromium.launch({
    executablePath: process.env.CHROME || "/usr/bin/google-chrome",
    headless: true,
  });
  const page = await browser.newPage();
  page.setDefaultTimeout(6000);
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(base);
  async function open(role) {
    const escaped = role.name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    const button = page
      .getByRole("navigation")
      .getByRole("button", { name: new RegExp(`^${escaped}\\b`) });
    await button.waitFor({ state: "visible" });
    await button.click();
    await page
      .getByRole("heading", { level: 1, name: role.name, exact: true })
      .waitFor();
  }
  const registered = Object.fromEntries(roles.map((r) => [r.role_id, r]));
  await open(registered["http_server"]);
  await server.editDraft(page, cli);
  await open(registered["http_client"]);
  await client.editDraft(page);
  await open(registered["arp_client"]);
  await arpClient.editDraft(page);
  for (const width of [1440, 390, 320]) {
    await page.setViewportSize({ width, height: 900 });
    for (const role of roles) {
      await open(role);
      const impl = page.locator(".page-header .role-implementation");
      if (role.implementation) {
        await impl.waitFor({ state: "visible" });
        assert.equal(
          (await impl.innerText()).trim(),
          `实现方案：${role.implementation}`,
          role.role_id,
        );
      } else {
        assert.equal(await impl.count(), 0, role.role_id);
      }
      assert.equal(
        await page.evaluate(() => document.documentElement.scrollWidth),
        width,
        role.role_id,
      );
      if (role.role_id === "bfd_peer") await checkPeerLayout(page, width);
    }
  }
  await open(registered["http_server"]);
  await server.checkDraft(page);
  await open(registered["http_client"]);
  await client.checkDraft(page);
  await open(registered["arp_client"]);
  await arpClient.checkDraft(page);
  await open(registered["test_counter"]);
  await counter.checkSharedState(page, invoke);
  const second = await browser.newPage();
  second.on("pageerror", (error) => errors.push(error.message));
  for (const invalid of ["?role_id=legacy-role", "?protocol=legacy"]) {
    await second.goto(base + "/" + invalid);
    await second.getByText(/该角色未发布/).waitFor();
    assert.equal(await second.getByRole("heading", { level: 1 }).count(), 0);
  }
  await counter.checkSecondPage(second, base);
  assert.deepEqual(errors, []);
  console.log(
    `${roles.length} registered pages, isolated state shared by CLI and two browser contexts`,
  );
} finally {
  await browser?.close();
  proc.kill();
  rmSync(root, { recursive: true, force: true });
}
