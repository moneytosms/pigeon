// Exercise the actual built WASM, but never connect to a real room or relay.
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const origin = "https://moneytosms.github.io";
const path = "/pigeon/guest/";
const nonce = "ab".repeat(32);
const fragment = Buffer.from(JSON.stringify({
  room: "00".repeat(16),
  host: "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
  nonce, relay: 0,
})).toString("base64url");
const root = new URL("../../../site/", import.meta.url);
const files = new Set([
  "guest/index.html", "guest/guest.css", "guest/guest.js",
  "guest/pkg/pigeon.js", "guest/pkg/pigeon_bg.wasm", "assets/paper.css", "assets/pigeon.svg",
]);
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
try {
  const page = await browser.newPage({ viewport: { width: 375, height: 745 }, serviceWorkers: "block" });
  page.setDefaultTimeout(8000);
  const seen = [], sockets = [], errors = [];
  page.on("pageerror", error => errors.push(error.name));
  await page.routeWebSocket("**/*", ws => { sockets.push(ws.url()); ws.close(); });
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    seen.push(url.href);
    const name = url.pathname.replace(/^\/pigeon\//, "") + (url.pathname.endsWith("/") ? "index.html" : "");
    if (url.origin !== origin || !files.has(name)) return route.abort();
    return route.fulfill({ path: fileURLToPath(new URL(name, root)) });
  });
  await page.goto(origin + path + "#" + fragment);
  const name = page.getByLabel("Your display name");
  await name.waitFor();
  assert.equal(page.url(), origin + path);
  assert.equal(sockets.length, 0, "do not contact relay before asking to join");
  assert.equal(await page.getByRole("log").count(), 0);
  await name.fill("Sam");
  await page.getByRole("button", { name: "Ask to join" }).click();
  await page.getByRole("button", { name: "Disconnect" }).waitFor();
  assert.equal(await page.evaluate(() => sessionStorage.length), 1);
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  await page.getByRole("button", { name: "Disconnect" }).click();
  assert.equal(await page.evaluate(() => sessionStorage.length), 0);
  assert.equal(await page.getByRole("log").count(), 0);
  assert(seen.some(url => url.endsWith("pigeon_bg.wasm")), "exercise built WebAssembly");
  assert([...seen, ...sockets].every(url => !url.includes(fragment) && !url.includes(nonce)));
  assert.deepEqual(errors, []);
  console.log("Browser guest WASM: fragment, consent and identity cleanup passed");
} finally {
  await browser.close();
}
