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
  await exercise(false);
  await exercise(true);
} finally {
  await browser?.close();
  await server.close();
}

async function exercise(relayed) {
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
  await page.addInitScript((marker) => {
    window.__PIGEON_PAIRED__ = marker;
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
    window.stall = () => {
      stalled = true;
    };
    window.__TAURI_INTERNALS__ = {
      async invoke(command, { action: a }) {
        if (command !== "paired" || "url" in a || "relay" in a) throw Error();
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
            if (a.body === "keep this draft") throw Error();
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
  }, relayed ? "relay" : true);
  const button = (name) => page.getByRole("button", { name, exact: true });
  const field = (name) => page.getByLabel(name, { exact: true });
  const visible = async () =>
    assert(
      await page.evaluate(
        () => document.documentElement.scrollWidth <= innerWidth,
      ),
    );
  await page.goto("http://127.0.0.1:4218/");
  await page.getByText(relayed ? /Connect two devices/ : /One shared OS/).waitFor();
  await page.getByText(/Keep both clients connected to renew automatically\. Chat stays in memory\./).waitFor();
  await button("Create a room").click();
  if (relayed) await page.getByText(/Exchange full pins separately/).waitFor();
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
  await page.getByText("Auto-renewing", { exact: true }).waitFor();
  await page.getByText(relayed ? /Encrypted via Iroh relay/ : /Encrypted on this computer/).waitFor();
  await chat.fill("keep this draft");
  await chat.press("Enter");
  await button("Dismiss").waitFor();
  assert.equal(await chat.inputValue(), "keep this draft");
  await button("Dismiss").click();
  await chat.fill("x\n".repeat(16));
  assert(await button("Send").isDisabled());
  await chat.fill("x\n".repeat(15));
  assert(await button("Send").isEnabled());
  await chat.fill("🙂".repeat(1024));
  assert(await button("Send").isEnabled());
  await chat.fill("🙂".repeat(1024) + "x");
  assert(await button("Send").isDisabled());
  await chat.fill("no\x1b");
  assert(await button("Send").isDisabled());
  // Synthetic paste input: the native textarea inserts text/plain, not
  // the alternate HTML. Don't read or write a developer's clipboard.
  await chat.evaluate((el) => {
    const dataTransfer = new DataTransfer();
    dataTransfer.setData("text/plain", "👩🏽‍💻\r\n:wave:");
    dataTransfer.setData("text/html", "<img src='https://invalid.test'>");
    el.setRangeText(
      dataTransfer.getData("text/plain"),
      0,
      el.value.length,
      "end",
    );
    el.dispatchEvent(
      new InputEvent("input", {
        bubbles: true,
        inputType: "insertFromPaste",
        dataTransfer,
      }),
    );
  });
  assert.equal(await chat.inputValue(), "👩🏽‍💻\n:wave:");
  assert(
    await chat.evaluate((el) =>
      el.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Enter",
          bubbles: true,
          cancelable: true,
          isComposing: true,
        }),
      ),
    ),
  );
  await chat.fill("");
  const literal =
    "09:30 https://x.test/:wave: `:wave:" + String.fromCharCode(96);
  await chat.pressSequentially(literal);
  assert.equal(await chat.inputValue(), literal);
  await chat.fill("");
  await chat.pressSequentially(":wa");
  await page.getByRole("option", { name: ":wave:" }).waitFor();
  await chat.press("Escape");
  assert.equal(await chat.inputValue(), ":wa");
  await chat.fill("");
  await chat.pressSequentially(":th");
  await chat.press("ArrowDown");
  await chat.press("Enter");
  assert.equal(await chat.inputValue(), "🤔");
  await chat.press("Shift+Enter");
  await chat.pressSequentially(":heart:");
  await chat.press("Space");
  await chat.pressSequentially(":smi");
  await page.getByRole("option", { name: ":smile:" }).click();
  assert.equal(await chat.inputValue(), "🤔\n❤️ 😄");
  await chat.press("Enter");
  await button("Retry").waitFor();
  assert.equal(
    await page.locator("article > div").first().textContent(),
    "🤔\n❤️ 😄",
  );
  await chat.fill("next");
  assert(await button("Send").isDisabled());
  await button("Retry").click();
  await page.getByText("Delivered", { exact: true }).waitFor();
  await page.getByTitle(/It may exist only in memory/).first().waitFor();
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
  if (relayed) {
    await page.getByText(/Verify the full host pin over a different/).waitFor();
    await field("Invite code").fill("relay01." + "a".repeat(43));
    await field("Host pin").fill("a".repeat(64));
    assert(await button("Request to join").isDisabled());
  }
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
  await page.close();
  console.log(
    "Paired UI (" + (relayed ? "relay" : "local") +
      "): synthetic approval, retry, safe text, leave and join passed",
  );
}
