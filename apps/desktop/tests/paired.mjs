// Synthetic native responses only. Never opens a real room or writes a token.
import { chromium } from "playwright-core";
import { preview } from "vite";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";
const server = await preview({
  root: fileURLToPath(new URL("../", import.meta.url)),
  preview: { host: "127.0.0.1", port: 4218, strictPort: true, open: false },
});
let browser;
try {
  browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
  const page = await browser.newPage({ viewport: { width: 680, height: 480 } });
  page.setDefaultTimeout(4500);
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.route("**/*", (route) => {
    if (new URL(route.request().url()).origin === "http://127.0.0.1:4218")
      return route.continue();
    errors.push("nonlocal request");
    return route.abort();
  });
  await page.addInitScript(() => {
    window.__PIGEON_PAIRED__ = true;
    let s = {
      phase: "idle",
      pending: 0,
      sending: false,
      owner: false,
      code: null,
      pin: null,
      expires: null,
      messages: [],
    };
    const open = () =>
      Object.assign(s, {
        phase: "open",
        pin: null,
        expires: Math.floor(Date.now() / 1000) + 1800,
      });
    window.review = () => Object.assign(s, { phase: "review", pin: null });
    window.allow = open;
    let stalled = false;
    window.stall = () => { stalled = true; };
    window.__TAURI_INTERNALS__ = {
      async invoke(command, { action: a }) {
        if (command !== "paired") throw Error();
        switch (a.type) {
          case "host":
            Object.assign(s, {
              phase: "hosting",
              owner: true,
              pin: "a".repeat(64),
            });
            break;
          case "reveal":
            return { ...s, code: "ab".repeat(500) };
          case "approve":
            if (a.pin !== "b".repeat(64)) throw Error();
            open();
            break;
          case "join":
            if (a.pin !== "a".repeat(64)) throw Error();
            Object.assign(s, { phase: "joining", pin: "b".repeat(64) });
            break;
          case "send":
            s.messages.push({ mine: true, body: a.body, delivered: false });
            s.pending = 1;
            break;
          case "retry":
            s.pending = 0;
            s.messages[0].delivered = true;
            s.messages.push({
              mine: false,
              body: "<img src='https://invalid.test'> @guest",
              delivered: true,
            });
            break;
          case "deny":
          case "revoke":
          case "leave":
            s = {
              phase: "idle",
              pending: 0,
              sending: false,
              owner: false,
              code: null,
              pin: null,
              expires: null,
              messages: [],
            };
            break;
          case "status":
            if (stalled) return new Promise(() => {});
            break;
          default:
            throw Error();
        }
        return structuredClone(s);
      },
    };
  });
  const button = (name) => page.getByRole("button", { name, exact: true });
  const field = (name) => page.getByLabel(name, { exact: true });
  const visible = async () =>
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
  await page.goto("http://127.0.0.1:4218/");
  await button("Create a room").click();
  assert.equal(await field("Invite code").count(), 0);
  await button("Reveal invite").click();
  await field("Invite code").waitFor();
  await page.waitForTimeout(550);
  assert.equal((await field("Invite code").inputValue()).length, 1000);
  await visible();
  await page.evaluate(() => window.review());
  await field("Guest pin").waitFor();
  assert.equal(await field("Invite code").count(), 0);
  await field("Guest pin").fill("b");
  assert(await button("Approve").isDisabled());
  await field("Guest pin").fill("b".repeat(64));
  await field("Guest pin").press("Enter");
  const chat = field("Message #general");
  await chat.fill("hello 🌳");
  await chat.press("Enter");
  await button("Retry").waitFor();
  await chat.fill("next");
  assert(await button("Send").isDisabled());
  await button("Retry").click();
  await page.getByText("Delivered", { exact: true }).waitFor();
  await page.getByText("<img src=", { exact: false }).waitFor();
  assert.equal(await page.locator("img").count(), 0);
  assert.equal(await chat.inputValue(), "next");
  await page.setViewportSize({ width: 340, height: 240 });
  await visible();
  await button("Revoke").click();
  await page.keyboard.press("Escape");
  await button("Leave").click();
  await button("Leave room").click();
  await button("Join a room").click();
  await field("Invite code").fill("ab");
  await field("Host pin").fill("a".repeat(64));
  await button("Request to join").click();
  assert.equal(await field("Guest pin").inputValue(), "b".repeat(64));
  await page.evaluate(() => window.allow());
  await chat.waitFor();
  assert.equal(await chat.inputValue(), "");
  await visible();
  assert.equal(
    await page.evaluate(() => localStorage.length + sessionStorage.length),
    0,
  );
  // An unresponsive bridge must not keep the invite or room on screen.
  await page.clock.install();
  await page.evaluate(() => window.stall());
  await page.clock.fastForward(1801_000);
  await page.getByRole("heading", { name: "Room expired" }).waitFor();
  assert.equal(await chat.count(), 0);
  await page.reload();
  await button("Create a room").click();
  await button("Reveal invite").click();
  await field("Invite code").waitFor();
  await page.evaluate(() => window.stall());
  await page.clock.runFor(6500);
  assert.equal(await field("Invite code").count(), 0);
  await page.getByText(/Room status unavailable/).waitFor();
  assert.equal(await button("Reveal invite").count(), 0);
  assert.deepEqual(errors, []);
  console.log(
    "Paired UI: synthetic approval, retry, safe text, leave and join passed",
  );
} finally {
  await browser?.close();
  await server.close();
}
