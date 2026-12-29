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
    const toggle = page.locator("button.mobile-nav-toggle");
    if (
      (await toggle.isVisible()) &&
      (await toggle.getAttribute("aria-expanded")) === "false"
    ) {
      await toggle.click();
    }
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
  await page.setViewportSize({ width: 1440, height: 900 });
  await open(registered["http_server"]);
  // Verify concise single-line brand subtitle on desktop.
  const brandSub = page.locator(".brand-sub");
  await brandSub.waitFor({ state: "visible" });
  const expectedProtocolCount = new Set(roles.map((r) => r.protocol)).size;
  assert.equal(
    (await brandSub.innerText()).trim(),
    `${expectedProtocolCount} 类协议 · ${roles.length} 个角色`,
  );
  const brandSubBox = await brandSub.boundingBox();
  assert.ok(brandSubBox && brandSubBox.height <= 24, `brand-sub height ${brandSubBox?.height}`);
  assert.equal(await page.locator("button.mobile-nav-toggle").isVisible(), false);

  await server.editDraft(page, cli);
  await open(registered["http_client"]);
  await client.editDraft(page);
  await open(registered["arp_client"]);
  await arpClient.editDraft(page);

  // Verify sidebar quick search filters roles without unmounting active drafts.
  const searchInput = page.getByRole("searchbox", { name: "筛选协议角色" });
  await searchInput.fill("dovecot");
  const navNames = page.locator(".protocol-navigation .protocol-nav-name");
  assert.deepEqual(
    await navNames.allInnerTexts(),
    ["IMAP Server", "POP3 Server"],
  );
  await searchInput.fill("no-matching-protocol-xyz");
  await page.locator(".sidebar-empty").waitFor({ state: "visible" });
  assert.equal(
    await page
      .getByRole("heading", { level: 1, name: registered["arp_client"].name, exact: true })
      .isVisible(),
    true,
  );
  await page.getByRole("button", { name: "清空筛选" }).click();
  assert.equal(await searchInput.inputValue(), "");
  assert.equal(
    await page.evaluate(() =>
      document.activeElement?.getAttribute("aria-label"),
    ),
    "筛选协议角色",
    "clear search should refocus search input",
  );
  assert.equal(await navNames.count(), roles.length);

  // Verify collapsible mobile drawer activates at the 900px breakpoint with zero overflow.
  await page.setViewportSize({ width: 900, height: 900 });
  const mobileToggle = page.locator("button.mobile-nav-toggle");
  const navDrawer = page.locator("#protocol-nav-drawer");
  await mobileToggle.waitFor({ state: "visible" });
  assert.equal(await mobileToggle.getAttribute("aria-expanded"), "false");
  assert.equal(await navDrawer.isVisible(), false);
  assert.equal(
    await page.evaluate(() => document.documentElement.scrollWidth),
    900,
    "900px collapsed",
  );

  for (const width of [1440, 390, 320]) {
    await page.setViewportSize({ width, height: 900 });
    if (width <= 900) {
      await mobileToggle.waitFor({ state: "visible" });
      assert.equal(await mobileToggle.getAttribute("aria-expanded"), "false", `collapsed at ${width}`);
      assert.equal(await navDrawer.isVisible(), false, `drawer hidden at ${width}`);
      const h1Box = await page.getByRole("heading", { level: 1 }).boundingBox();
      assert.ok(h1Box && h1Box.y < 220, `heading near top at ${width}px, got y=${h1Box?.y}`);
    }
    for (const role of roles) {
      await open(role);
      if (width <= 900) {
        assert.equal(
          await mobileToggle.getAttribute("aria-expanded"),
          "false",
          `auto-collapsed after selecting ${role.role_id} at ${width}`,
        );
        assert.equal(
          await navDrawer.isVisible(),
          false,
          `drawer hidden after selecting ${role.role_id} at ${width}`,
        );
      }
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
    if (width === 390 || width === 320) {
      // Verify expanded mobile drawer + search has zero horizontal overflow and keyboard Escape works.
      await mobileToggle.click();
      assert.equal(await mobileToggle.getAttribute("aria-expanded"), "true");
      assert.equal(await navDrawer.isVisible(), true);
      assert.equal(
        await page.evaluate(() => document.documentElement.scrollWidth),
        width,
        `${width}px expanded drawer`,
      );
      await searchInput.fill("dovecot");
      assert.deepEqual(
        await navNames.allInnerTexts(),
        ["IMAP Server", "POP3 Server"],
      );
      assert.equal(
        await page.evaluate(() => document.documentElement.scrollWidth),
        width,
        `${width}px expanded drawer with search`,
      );
      if (width === 390) {
        // First Escape clears active search query while keeping the drawer open.
        await page.keyboard.press("Escape");
        assert.equal(await searchInput.inputValue(), "");
        assert.equal(await mobileToggle.getAttribute("aria-expanded"), "true");
        assert.equal(await navDrawer.isVisible(), true);
      } else {
        await page.getByRole("button", { name: "清空筛选" }).click();
        assert.equal(await searchInput.inputValue(), "");
        assert.equal(
          await page.evaluate(() =>
            document.activeElement?.getAttribute("aria-label"),
          ),
          "筛选协议角色",
          "clear search at 320px should refocus search input",
        );
      }
      // Escape when search is empty closes the drawer and restores focus to the mobile toggle.
      await page.keyboard.press("Escape");
      assert.equal(await mobileToggle.getAttribute("aria-expanded"), "false");
      assert.equal(await navDrawer.isVisible(), false);
      assert.equal(
        await page.evaluate(() =>
          document.activeElement?.classList.contains("mobile-nav-toggle"),
        ),
        true,
        `Escape at ${width}px should refocus mobile-nav-toggle`,
      );
      if (width === 390) {
        // Opening drawer on mobile -> resizing to desktop -> resizing back to mobile must collapse drawer.
        await mobileToggle.click();
        assert.equal(await mobileToggle.getAttribute("aria-expanded"), "true");
        await page.setViewportSize({ width: 1440, height: 900 });
        assert.equal(await navDrawer.isVisible(), true);
        assert.equal(await mobileToggle.isVisible(), false);
        await page.setViewportSize({ width: 390, height: 900 });
        await mobileToggle.waitFor({ state: "visible" });
        assert.equal(await mobileToggle.getAttribute("aria-expanded"), "false");
        assert.equal(await navDrawer.isVisible(), false);
      }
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
