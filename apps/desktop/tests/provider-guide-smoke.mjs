// Test the built app with fixed local assets, without a server or provider.
import { strict as assert } from "node:assert";
import { readdir } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const dist = fileURLToPath(new URL("../dist/", import.meta.url));
const url = "https://pigeon.invalid/";
const assets = new Map([[url, dist + "index.html"]]);
assets.set(url + "pigeon.svg", dist + "pigeon.svg");
for (const file of await readdir(dist + "assets")) {
  if (/^index-[\w-]+\.(css|js)$/.test(file))
    assets.set(url + "assets/" + file, dist + "assets/" + file);
}
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
try {
  const page = await browser.newPage({ serviceWorkers: "block" });
  const errors = [];
  page.setDefaultTimeout(4000);
  page.on("pageerror", (error) => errors.push(error.message));
  await page.route("**/*", async (route) => {
    const path = assets.get(route.request().url());
    if (path) return route.fulfill({ path });
    errors.push("Unexpected request");
    await route.abort();
  });
  await page.goto(url);
  const draft = page.locator("#draft");
  // A sample assistant message may already be present. Sending a mention
  // must work without setup and cannot turn it into a live conversation.
  const samples = page.locator('article[aria-label$=" · pigeon"]');
  await draft.waitFor();
  const originalSamples = await samples.count();
  await draft.fill("@Arjun Human-only fixture");
  await draft.press("Enter");
  const sent = page.locator("article").filter({ hasText: "Human-only fixture" });
  await sent.waitFor();
  assert(!(await sent.getAttribute("aria-label")).endsWith(" · pigeon"));
  await draft.fill("Synthetic draft");
  const settings = page.getByRole("dialog", { name: "Settings" });
  const section = settings.getByRole("region", { name: "My pigeon" });
  const summary = section.getByText("Provider setup guide", { exact: true });
  const choose = (name) => section.getByRole("button", { name, exact: true });
  for (const [width, height] of [[1280, 800], [680, 480], [340, 240]]) {
    await page.setViewportSize({ width, height });
    await page.keyboard.press("Control+,");
    await summary.focus();
    await page.keyboard.press("Enter");
    await section.getByText("Paused · No provider connected", { exact: true }).waitFor();
    assert.equal(await choose("Codex").getAttribute("aria-pressed"), "true");
    assert.equal(await section.locator("code").textContent(), "codex login status");
    await choose("Claude Code").focus();
    await page.keyboard.press("Space");
    assert.equal(await section.locator("code").textContent(), "claude auth status --text");
    assert(await settings.evaluate((node) => node.scrollWidth <= node.clientWidth));
    await choose("Other CLIs").click();
    await section.getByText(/no verified adapter/).waitFor();
    assert.equal(await section.locator("code,input,form,a,textarea").count(), 0);
    assert.equal(await section.locator("button").count(), 3);
    await page.keyboard.press("Escape");
    await settings.waitFor({ state: "detached" });
    assert.equal(await draft.inputValue(), "Synthetic draft");
  }
  await page.setViewportSize({ width: 1280, height: 720 });
  await sent.waitFor();
  assert.equal(await samples.count(), originalSamples);
  assert.equal(await sent.count(), 1);
  assert(await page.evaluate(() => localStorage.length === 0 && sessionStorage.length === 0));
  await page.addInitScript(() => {
    window.__PIGEON_SNAPSHOT__ = btoa(JSON.stringify({
      version: 1, channel: "general", expires: Math.floor(Date.now() / 1000) + 60,
      messages: ["Fixture"],
    }));
  });
  await page.reload();
  await page.getByText("Fixture", { exact: true }).waitFor();
  await page.keyboard.press("Control+,");
  assert.equal(await settings.count(), 0);
  assert.equal(await page.locator(".provider-guide").count(), 0);
  assert.deepEqual(errors, []);
  console.log("Provider guide: keyboard, scope, reset, narrow layout and offline checks passed.");
} finally {
  await browser.close();
}
