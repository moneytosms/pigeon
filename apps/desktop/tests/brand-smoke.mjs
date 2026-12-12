// After pnpm build: node apps/desktop/tests/brand-smoke.mjs
// Serve only the bundled app and its carrier, under the native preview CSP.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const config = JSON.parse(await readFile(new URL("../src-tauri/tauri.conf.json", import.meta.url), "utf8"));
const origin = "https://pigeon.invalid";
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
try {
  const context = await browser.newContext({
    serviceWorkers: "block",
    reducedMotion: "no-preference",
    viewport: { width: 1366, height: 768 },
  });
  const errors = [];
  await context.route("**/*", async (route) => {
    const request = route.request();
    const url = new URL(request.url());
    const allowed = /^\/(?:index\.html|pigeon\.svg|assets\/[\w-]+\.(?:js|css))$/;
    if (request.method() !== "GET" || url.origin !== origin || !allowed.test(url.pathname)) {
      errors.push("Unexpected request");
      return route.abort();
    }
    await route.fulfill({
      path: fileURLToPath(new URL("../dist" + url.pathname, import.meta.url)),
      headers: { "Content-Security-Policy": config.app.security.csp },
    });
  });
  const p = await context.newPage();
  p.setDefaultTimeout(6000);
  p.on("pageerror", (e) => errors.push(e.message));
  p.on("console", (m) => {
    if (m.type() === "error") errors.push(m.text());
  });
  // Capture events before navigation so a slow runner cannot miss the greeting.
  await p.addInitScript(() => {
    window.greeting = { started: [], ended: [] };
    for (const [event, key] of [["animationstart", "started"], ["animationend", "ended"]]) {
      document.addEventListener(event, (e) => {
        if (e.target.closest(".rail > .carrier")) window.greeting[key].push(e.animationName);
      });
    }
  });
  const checkMark = async (selector) => {
    await p.locator(selector).waitFor();
    // An empty <use> still has an SVG container. Check each drawn part.
    await p.waitForFunction((query) => {
      const parts = document.querySelectorAll(query + " use");
      return parts.length === 5 && [...parts].every((part) => part.getBBox().width > 0);
    }, selector);
  };
  const rail = ".rail > .carrier";
  await p.goto(origin + "/index.html");
  await checkMark(rail);
  await p.getByRole("img", { name: "Pigeon", exact: true }).waitFor();
  assert.equal(await p.locator(".app.light").count(), 0);
  await p.waitForFunction(() => window.greeting.ended.length >= 3);
  const expected = ["carrier-blink", "carrier-lift", "carrier-nod"];
  const { started, ended } = await p.evaluate(() => window.greeting);
  assert.deepEqual(started.sort(), expected);
  assert.deepEqual(ended.sort(), expected);

  await p.emulateMedia({ reducedMotion: "reduce" });
  await p.reload();
  await checkMark(rail);
  await p.keyboard.press("Control+,");
  await p.getByText("Light theme", { exact: true }).click();
  await p.keyboard.press("Escape");
  await p.locator(".app.light").waitFor();
  await checkMark(rail);
  await p.getByRole("button", { name: "Demo guide" }).click();
  await checkMark(".demo-guide .carrier");
  const staticMarks = async () => {
    assert(await p.evaluate(() => [...document.querySelectorAll(".carrier, .carrier *")]
      .every((n) => getComputedStyle(n).animationName === "none")));
    assert.deepEqual(await p.evaluate(() => window.greeting.started), []);
  };
  await staticMarks();
  await p.keyboard.press("Escape");
  for (const [width, height] of [[680, 480], [340, 240]]) {
    await p.setViewportSize({ width, height });
    await checkMark(".mobile .carrier");
    assert(await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await p.getByRole("button", { name: "Channels", exact: true }).click();
    await checkMark("dialog .carrier");
    await staticMarks();
    await p.keyboard.press("Escape");
  }
  // Native shells use the static raster. Verify it decodes as a single frame.
  const icon = await readFile(new URL("../src-tauri/icons/carrier.png", import.meta.url));
  assert.equal(icon.includes(Buffer.from("acTL")), false, "unexpected animated PNG");
  assert.deepEqual(await p.evaluate(async (bytes) => {
    const bitmap = await createImageBitmap(new Blob([new Uint8Array(bytes)], { type: "image/png" }));
    const size = [bitmap.width, bitmap.height];
    bitmap.close();
    return size;
  }, [...icon]), [256, 256]);
  assert.deepEqual(errors, []);
  console.log("Carrier smoke passed");
} finally {
  await browser.close();
}
