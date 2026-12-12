// Opt-in diagnostic: build the genuine app in memory with a seeded demo adapter.
// No benchmark route, fixture data, server or debug hook enters the shipped bundle.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { build } from "vite";
import { chromium } from "playwright-core";

const seed = (api) => {
  const room = api.rooms()[0];
  const channel = room.channels.find((c) => c.name === "backend");
  for (let i = channel.messages.length; i < 9970; ++i) {
    api.post(room.id, channel.id, {
      body: "Sample meeting " + i + " [check-" + i + "] · കാക്ക 🕊 · " +
        (i % 4 === 0 ? "Second line\n" + "x".repeat(100) : "Ready for review."),
      mentions: [],
    });
  }
  return api;
};
const root = fileURLToPath(new URL("../", import.meta.url));
let seeded = false;
const output = await build({
  root,
  configFile: false,
  logLevel: "error",
  plugins: [{
    name: "private-large-room-fixture",
    enforce: "pre",
    transform(code, id) {
      if (id !== root + "src/main.tsx") return;
      const entry = "api={demo()}";
      assert.equal(code.split(entry).length, 2, "expected one demo entry point");
      seeded = true;
      return code.replace(entry, "api={(" + seed.toString() + ")(demo())}");
    },
  }],
  build: { write: false },
});
assert(seeded);
const files = new Map(output.output.map((asset) => [
  "/" + asset.fileName, asset.type === "asset" ? asset.source : asset.code,
]));
files.set("/pigeon.svg", await readFile(new URL("../public/pigeon.svg", import.meta.url)));
const origin = "http://127.0.0.1";
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
try {
  const page = await browser.newPage({
    viewport: { width: 1366, height: 768 }, serviceWorkers: "block",
  });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", () => errors.push("script error"));
  await page.route("**/*", async (route) => {
    const url = new URL(route.request().url());
    const path = url.pathname === "/" ? "/index.html" : url.pathname;
    if (url.origin !== origin || !files.has(path)) {
      errors.push("unexpected request");
      return route.abort();
    }
    const contentType = path.endsWith(".js") ? "application/javascript"
      : path.endsWith(".svg") ? "image/svg+xml"
      : path.endsWith(".css") ? "text/css" : "text/html";
    await route.fulfill({ contentType, body: files.get(path) });
  });
  await page.goto(origin);
  const draft = page.locator("textarea");
  await draft.waitFor();
  await page.getByText("[check-9969]", { exact: false }).waitFor();

  // Capture in-page event to first visible DOM observation on an animation
  // frame. This excludes automation round trips. It is not a GPU paint metric.
  async function measure(control, marker, action, event, selector) {
    await control.evaluate((el, { event, marker, selector }) => {
      window.observation = null;
      el.addEventListener(event, () => {
        const start = performance.now();
        function observe() {
          const found = [...document.querySelectorAll(selector)].find((row) =>
            row.textContent.includes(marker));
          if (found) {
            const rect = found.getBoundingClientRect();
            const parent = found.closest(".timeline, dialog").getBoundingClientRect();
            if (rect.height && rect.bottom > parent.top && rect.top < parent.bottom) {
              window.observation = { ms: performance.now() - start };
              return;
            }
          }
          if (performance.now() - start < 4500) requestAnimationFrame(observe);
        }
        requestAnimationFrame(observe);
      }, { capture: true, once: true });
    }, { event, marker, selector });
    await action();
    const measured = await page.waitForFunction(() => window.observation);
    const { ms } = await measured.jsonValue();
    await measured.dispose();
    return ms;
  }
  const sends = [], searches = [];
  for (let i = 0; i < 30; i++) {
    const marker = "Local send #" + (9971 + i);
    await draft.fill(marker);
    sends.push(await measure(draft, marker, () => draft.press("Enter"), "keydown", ".timeline .body"));
  }
  assert.match(await page.locator("main .sr").innerText(), /10000 messages\./);
  const mounted = await page.locator(".timeline article").count();
  assert(mounted > 0 && mounted < 100, "timeline did not virtualize");
  await draft.press("Control+f");
  const search = page.getByRole("searchbox");
  await search.waitFor();
  for (let i = 0; i < 30; i++) {
    const marker = "[check-" + (107 + i * 311) + "]";
    searches.push(await measure(search, marker, () => search.fill(marker), "input", ".result"));
  }
  await search.press("Enter");
  await page.locator(".jump").waitFor();
  assert.deepEqual(errors, []);
  function stats(values) {
    const sorted = values.slice(5).sort((a, b) => a - b);
    const p = (fraction) => Number(sorted[Math.ceil(fraction * sorted.length) - 1].toFixed(2));
    return { samples: sorted.length, p50ms: p(0.5), p95ms: p(0.95) };
  }
  console.log(JSON.stringify({
    browser: browser.version(), rows: 10000, mounted, send: stats(sends), search: stats(searches),
  }));
} finally {
  await browser.close();
}
