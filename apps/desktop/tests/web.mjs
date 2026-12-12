// A static copy with no owner capability must not show data or contact the API.
import assert from "node:assert/strict";
import { readdir, readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";
import { preview } from "vite";

const root = fileURLToPath(new URL("../", import.meta.url));
const assets = root + "dist-web/assets/";
const scripts = (await readdir(assets)).filter((file) => file.endsWith(".js"));
assert(scripts.length);
for (const file of scripts)
  assert.doesNotMatch(
    await readFile(assets + file, "utf8"),
    /__TAURI_INTERNALS__|__PIGEON_(PAIRED|SNAPSHOT)__/,
    "web builds should not contain native entry points",
  );

const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
try {
  for (const base of ["/", "/pigeon/"]) {
    const server = await preview({
      root,
      base,
      build: { outDir: "dist-web" },
      preview: { host: "127.0.0.1", port: 4221, strictPort: true, open: false },
    });
    try {
      const page = await browser.newPage({
        viewport: { width: base === "/" ? 1280 : 680, height: 600 },
        serviceWorkers: "block",
      });
      const url = "http://127.0.0.1:4221" + base;
      const errors = [];
      page.setDefaultTimeout(5000);
      page.on("pageerror", (error) => errors.push(error.message));
      page.on("console", (m) => {
        if (m.type() === "error") errors.push(m.text());
      });
      await page.route("**/*", (route) => {
        const req = route.request();
        if (
          req.url().startsWith(url) &&
          req.method() === "GET" &&
          (req.url() === url + "pigeon.svg" ||
            ["document", "stylesheet", "script", "image"].includes(
              req.resourceType(),
            ))
        )
          return route.continue();
        errors.push("Unexpected browser request: " + req.resourceType());
        return route.abort();
      });
      await page.addInitScript(() => {
        // A static host cannot switch the owner UI into a native session.
        Object.defineProperty(window, "__TAURI_INTERNALS__", {
          get() {
            throw Error("Browser touched native API");
          },
        });
        window.__PIGEON_PAIRED__ = true;
        window.__PIGEON_SNAPSHOT__ = "not a snapshot";
      });
      await page.goto(url + "#malformed");
      await page.getByText("Pigeon is offline").waitFor();
      assert.equal(page.url(), url, "remove fragments before rendering");
      assert.equal(
        await page.locator('link[rel="icon"]').evaluate((el) => el.href),
        url + "pigeon.svg",
      );
      if (base !== "/")
        await page.setViewportSize({ width: 1280, height: 600 });
      await page.waitForFunction(() => {
        const parts = document.querySelectorAll(".entry-screen .carrier use");
        return (
          parts.length === 5 &&
          [...parts].every((part) => part.getBBox().width > 0)
        );
      });
      assert.equal(await page.locator("article, textarea, input").count(), 0);
      await page.getByRole("button", { name: "Retry" }).click();
      await page.reload();
      await page.getByText("Pigeon is offline").waitFor();
      assert.equal(await page.locator("article, textarea, input").count(), 0);
      assert.deepEqual(await page.evaluate(() => [localStorage.length, sessionStorage.length]), [0, 0]);
      assert.deepEqual(errors, []);
      await page.close();
      console.log("Owner web without authorization stays offline:", base);
    } finally {
      await server.close();
    }
  }
} finally {
  await browser.close();
}
