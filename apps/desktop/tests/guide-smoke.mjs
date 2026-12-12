// Use the built app only, with an ephemeral local preview and no external calls.
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";
import { preview } from "vite";

const server = await preview({
  root: fileURLToPath(new URL("../", import.meta.url)),
  preview: { host: "127.0.0.1", port: 0, open: false },
});
let browser;
try {
  const url = server.resolvedUrls.local[0];
  const errors = [];
  browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
  const p = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  p.setDefaultTimeout(4000);
  p.on("pageerror", (e) => errors.push(e.message));
  p.on("console", (m) => {
    if (m.type() === "error") errors.push(m.text());
  });
  await p.route("**/*", async (route) => {
    if (new URL(route.request().url()).origin === new URL(url).origin)
      return route.continue();
    errors.push("Unexpected nonlocal request");
    await route.abort();
  });
  await p.goto(url);
  const button = (name) => p.getByRole("button", { name, exact: true });
  const guide = p.getByRole("dialog", { name: "Demo guide" });
  const draft = p.locator("#draft");
  const key = (name) => p.keyboard.press(name);
  const focused = (el) => el.evaluate((node) => node === document.activeElement);
  const step = (n) => guide.getByText(`Step ${n} of 4`, { exact: true }).waitFor();
  const entry = button("Demo guide");
  assert.equal(await entry.innerText(), "Demo guide");
  await entry.click();
  await guide.getByText("Welcome to Pigeon").waitFor();
  await guide.getByText("docs/human-chat.md").waitFor();
  await guide.getByText(/read-only snapshot from the CLI/).waitFor();
  await button("Skip").click();
  await draft.fill("Keep this draft");
  assert.equal(await guide.count(), 0);
  await key("Control+/");
  await step(1);
  assert(await focused(button("Next")));
  assert(await button("Back").isDisabled());
  await key("Enter");
  await step(2);
  await key("ArrowLeft");
  await step(1);
  await key("ArrowRight");
  await step(2);
  await key("Enter");
  await step(3);
  await key("Enter");
  await step(4);
  await key("Enter");
  await guide.waitFor({ state: "detached" });
  assert(await focused(draft));
  assert.equal(await draft.inputValue(), "Keep this draft");
  await button("Demo guide").click();
  await step(1);
  await key("Escape");
  await guide.waitFor({ state: "detached" });
  assert(await focused(button("Demo guide")));
  await key("Control+,");
  await p.getByText("Light theme").click();
  await p.getByText("Send on Enter").click();
  await button("Open demo guide").click();
  await step(1);
  await button("Next").click();
  await guide.getByText(/Ctrl or ⌘ \+ Enter sends/).waitFor();
  await button("Back").click();
  await step(1);
  await button("Skip").click();
  await guide.waitFor({ state: "detached" });
  assert(await focused(button("Demo guide")));
  for (const [width, height] of [[680, 480], [340, 240]]) {
    await p.setViewportSize({ width, height });
    assert.equal((await entry.innerText()).toLowerCase(), width <= 450 ? "guide" : "demo guide");
    await entry.click();
    for (let i = 1; i <= 4; ++i) {
      await step(i);
      assert(await guide.evaluate((el) => el.scrollWidth <= el.clientWidth));
      assert(await p.evaluate(() => document.body.scrollWidth <= innerWidth));
      const next = button(i === 4 ? "Done" : "Next");
      assert(await next.evaluate((el) => el.getBoundingClientRect().bottom <= innerHeight));
      await next.click();
    }
    await guide.waitFor({ state: "detached" });
  }
  assert.equal(await draft.inputValue(), "Keep this draft");
  assert(await p.evaluate(() => localStorage.length === 0 && sessionStorage.length === 0));
  await p.reload();
  await draft.waitFor();
  assert.equal(await draft.inputValue(), "");
  await p.addInitScript(() => {
    window.__PIGEON_SNAPSHOT__ = btoa(JSON.stringify({
      version: 1, channel: "general", expires: Math.floor(Date.now() / 1000) + 60,
      messages: ["synthetic snapshot"],
    }));
  });
  await p.reload();
  await p.getByText("synthetic snapshot").waitFor();
  await key("Control+/");
  assert.equal(await button("Demo guide").count(), 0);
  assert.equal(await guide.count(), 0);
  assert.deepEqual(errors, []);
  console.log("Optional guide, keyboard navigation, draft isolation and snapshot exclusion passed");
} finally {
  await browser?.close();
  await server.close();
}
