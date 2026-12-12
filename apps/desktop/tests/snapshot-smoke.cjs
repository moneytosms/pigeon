// Feed a synthetic CLI snapshot as stdin. No network server is needed.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require("playwright-core");

(async () => {
  const bytes = fs.readFileSync(0);
  const data = JSON.parse(bytes);
  assert.equal(data.channel, "general");
  assert.deepEqual(data.messages, ["A 🕊", "<img src=https://example.invalid/>", "z".repeat(3000)]);
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
  try {
    const p = await browser.newPage({ viewport: { width: 1320, height: 720 } });
    p.setDefaultTimeout(4000);
    const errors = [];
    p.on("pageerror", (e) => errors.push(e.message));
    await p.route("**/*", (route) => {
      const url = new URL(route.request().url());
      if (url.origin === "https://fixture.invalid" && /^\/(?:index\.html|pigeon\.svg|assets\/[\w-]+\.(?:js|css))$/.test(url.pathname))
        return route.fulfill({ path: path.join(__dirname, "../dist", url.pathname) });
      errors.push(url.href);
      return route.abort();
    });
    await p.addInitScript((encoded) => {
      Object.defineProperty(window, "__PIGEON_SNAPSHOT__", { value: encoded, configurable: true });
    }, bytes.toString("base64"));
    await p.goto("https://fixture.invalid/index.html");
    await p.getByText("A 🕊", { exact: true }).waitFor();
    assert.equal(await p.locator("textarea, img, a").count(), 0);
    assert.equal(await p.locator("article").count(), 3);
    assert.equal(await p.evaluate(() => Object.hasOwn(window, "__PIGEON_SNAPSHOT__")), false);
    for (const width of [1320, 680, 340]) {
      await p.setViewportSize({ width, height: 480 });
      assert(await p.evaluate(() =>
        document.body.scrollWidth <= innerWidth &&
        document.querySelector("section").scrollWidth <= document.querySelector("section").clientWidth));
    }
    await p.keyboard.press("Control+f");
    await p.keyboard.type("example");
    assert.equal(await p.locator("article").count(), 1);
    await p.keyboard.press("Escape");
    assert.equal(await p.locator("article").count(), 3);
    await p.evaluate(() => { Date.now = () => Number.MAX_SAFE_INTEGER; });
    await p.getByText("This snapshot is unavailable or has expired.").waitFor();
    assert.equal(await p.locator("article, input, textarea").count(), 0);
    assert.deepEqual(errors, []);
    console.log("Read-only snapshot smoke passed");
  } finally {
    await browser.close();
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
