// Maintainer-only: export the resting vector as the native WebKit/GTK icon.
// No downloads or network. Reuse the workspace's locked Playwright API.
import { chromium } from "playwright-core";
import { readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";

const input = new URL("../apps/desktop/public/pigeon.svg", import.meta.url);
const output = new URL("../apps/desktop/src-tauri/icons/carrier.png", import.meta.url);
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
try {
  const page = await browser.newPage({
    viewport: { width: 256, height: 256 },
    reducedMotion: "reduce",
    javaScriptEnabled: false,
  });
  await page.route("**/*", (route) => route.abort());
  // Remove animation definitions before rasterization. SVG image documents
  // need not inherit the containing page's motion preference in all WebKits.
  const still = (await readFile(input, "utf8")).replace(/<style>[\s\S]*?<\/style>/, "");
  assert(!still.includes("<style"));
  const svg = Buffer.from(still).toString("base64");
  await page.setContent(
    '<body style="margin:0"><img width="256" height="256" src="data:image/svg+xml;base64,' + svg + '">',
  );
  const png = await page.screenshot({ omitBackground: true });
  assert.equal(png.readUInt32BE(16), 256);
  assert.equal(png.readUInt32BE(20), 256);
  assert.equal(png[25], 6, "must be RGBA");
  await writeFile(output, png);
  console.log("Rendered", fileURLToPath(output), "with Chromium", browser.version());
} finally {
  await browser.close();
}
