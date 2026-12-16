// Keep the retired sample's safety cases at the actual workspace IPC boundary.
// Intercept all browser resources. No real peer, daemon or provider is contacted.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { fileURLToPath } from "node:url";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";

const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
try {
  const page = await browser.newPage({ serviceWorkers: "block" });
  const origin = "https://fixture.invalid";
  const errors = [];
  page.setDefaultTimeout(10_000);
  page.on("pageerror", e => errors.push(e.message));
  await page.route("**/*", route => {
    const { origin: host, pathname } = new URL(route.request().url());
    if (host === origin && /^\/(?:index\.html|pigeon\.svg|assets\/[\w-]+\.(?:js|css|svg))$/.test(pathname))
      return route.fulfill({ path: fileURLToPath(new URL("../dist" + pathname, import.meta.url)) });
    errors.push("unexpected request");
    return route.abort();
  });
  await page.addInitScript(() => {
    const sampleTime = Math.floor(Date.now() / 1000) - 300;
    const members = [
      { name: "Me", id: "self", mine: true },
      { name: "Mira", id: "recipient" },
      { name: "Mira", id: "guest", guest: true },
    ];
    window.deliveries = [];
    window.privateRequests = [];
    window.askReviews = [];
    window.finishPrivate = undefined;
    window.unexpected = [];
    window.__TAURI_INTERNALS__ = {
      async invoke(cmd, { request: q }) {
        if (cmd === "workspace") {
          // Like the shell's allowlist in front of a daemon without the newer
          // room features: their capability probes are refused up front.
          if (["channels", "pins", "room_extend", "ask_clear"].includes(q.op) || "reply_to" in q || "expires" in q)
            throw "invalid_request";
          switch (q.op) {
            case "status": return { name: "Me" };
            case "notify_settings": return { enabled: true, preview: false, muted: [] };
            case "ask_inbox": return window.askReviews.length ? [] : [{
              id: "draft", request_id: "draft", room: "First", asker: "recipient",
              question: "Will the code fit?", status: "running", answer: null,
              at: sampleTime, automatic: false,
            }];
            case "ask_review": window.askReviews.push(q); return {};
            case "providers": return [{
              id: "codex", installed: true, version: "1.2.3", signed_in: true, approval_only: true,
            }];
            case "sessions": return ["/fixture/alpha", "/fixture/beta"].map((project, index) => ({
              id: ["alpha-thread", "beta-thread"][index],
              project, state: "recent", at: 10,
            })).filter(s => !q.project || s.project === q.project);
            case "query":
              window.privateRequests.push(q);
              return new Promise(resolve => { window.finishPrivate = resolve; });
            case "cancel":
              window.privateRequests.push(q);
              return {};
            case "watch": return {
              agents: [], folders: [], timeline: [], counts: {}, needs_you: 0,
              sprites: [], colors: [], now: sampleTime,
            };

            case "rooms": return ["First", "Second"].map(id =>
              ({ name: id, id, state: "open", owner: true, members, pending: [] }));
            case "tail": return q.room === "First" ? [
              { name: "Me", id: "human", author: "self", kind: "human", at: sampleTime, mine: true,
                delivered: true, room: "First", target: "recipient", text: "Mira, is the route ready to test?" },
              { name: "Mira", id: "reply", author: "recipient", kind: "pigeon", at: sampleTime + 30,
                room: "First", reply_to: "human",
                text: "Yes. The route is behind the new settings flag. Check the staging workspace before trying it in a shared room." },
              { name: "Me", id: "declined-ask", author: "self", kind: "human", at: sampleTime + 40,
                mine: true, delivered: true, room: "First", target: "recipient", text: "Can you check the preview?" },
              { name: "Mira", id: "status", author: "recipient", kind: "ask_status", at: sampleTime + 50,
                room: "First", reply_to: "declined-ask", text: "declined" },
              { name: "Mira", id: "one", author: "recipient", kind: "human", at: sampleTime + 60,
                text: "<img src=https://example.invalid/> @Mira" },
            ] : [];
            case "send":
              window.deliveries.push(q);
              return {};
          }
        }
        window.unexpected.push([cmd, q.op]);
        throw Error("Unexpected owner operation");
      },
    };
  });
  await page.goto(origin + "/index.html");
  const change = async name => {
    await page.getByRole("button", { name, exact: true }).click();
    await page.getByRole("heading", { name, exact: true }).waitFor();
  };
  await change("First");
  const input = page.getByRole("textbox", { name: "Message", exact: true });
  const send = page.getByRole("button", { name: "Send", exact: true });
  await page.getByText("<img src=https://example.invalid/> @Mira").waitFor();
  await page.getByRole("button", { name: "Cancel draft" }).click();
  await page.waitForFunction(() => window.askReviews.length === 1);
  assert.deepEqual(await page.evaluate(() => window.askReviews), [
    { op: "ask_review", request_id: "draft", decision: "decline" },
  ]);
  await page.getByRole("button", { name: "Cancel draft" }).waitFor({ state: "hidden" });
  const mine = page.locator("article.own .bubble").first();
  const theirs = page.locator("article.their .bubble").first();
  async function assertChatLayout() {
    const [myBox, theirBox] = await Promise.all([mine.boundingBox(), theirs.boundingBox()]);
    assert(myBox && theirBox && myBox.x > theirBox.x, "message authors occupy opposite sides");
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  }
  await assertChatLayout();
  await page.locator(".pigeon-label").getByText("pigeon", { exact: true }).waitFor();
  await page.locator("article").filter({ hasText: "is the route ready to test?" })
    .getByText("Answered", { exact: true }).waitFor();
  await page.locator("article").filter({ hasText: "Can you check the preview?" })
    .getByText("Teammate declined", { exact: true }).waitFor();
  assert.equal(await page.getByText("declined", { exact: true }).count(), 0);
  if (process.env.PIGEON_UI_PROOF) {
    const proof = process.env.PIGEON_UI_PROOF;
    await mkdir(proof, { recursive: true });
    await page.setViewportSize({ width: 1380, height: 840 });
    await page.screenshot({ path: join(proof, "chat-wide.png"), animations: "disabled" });
    await page.setViewportSize({ width: 400, height: 800 });
    await assertChatLayout();
    await page.screenshot({ path: join(proof, "chat-narrow.png"), animations: "disabled" });
    await page.setViewportSize({ width: 1280, height: 720 });
  }
  assert.equal(await page.locator("article img, article a").count(), 0);
  for (const sample of ["  ", "🐦".repeat(1025), "x\n".repeat(16), "line\u202ehidden"]) {
    await input.fill(sample);
    assert(await send.isDisabled());
  }
  await input.fill("🐦".repeat(1024));
  assert(await send.isEnabled());
  for (const sample of ["> @Mi", "email@Mi", "`@Mi", "```\n@Mi"]) {
    await input.fill("");
    const [first, second] = sample.split("\n");
    await input.pressSequentially(first);
    if (second) {
      await input.press("Shift+Enter");
      await input.pressSequentially(second);
    }
    assert.equal(await page.getByRole("listbox").count(), 0, JSON.stringify([sample, await input.inputValue()]));
  }
  await input.fill("@Mira literal");
  await input.press("Enter");
  await page.waitForFunction(() => window.deliveries.length === 1);
  await input.pressSequentially("@Mi");
  assert.equal(await page.getByRole("option").count(), 1, "never target a browser guest");
  await input.press("Enter");
  await page.getByRole("button", { name: "Clear tag" }).waitFor();
  await input.fill("private draft");
  await change("Second");
  assert.equal(await input.inputValue(), "", "no cross-room draft");
  assert.equal(await page.getByRole("button", { name: "Clear tag" }).count(), 0);
  await input.fill("ordinary text");
  await input.press("Enter");
  await page.waitForFunction(() => window.deliveries.length === 2);
  assert.deepEqual(await page.evaluate(() => window.deliveries), [
    { op: "send", room: "First", text: "@Mira literal" },
    { op: "send", room: "Second", text: "ordinary text" },
  ]);
  await page.getByRole("button", { name: "Agents", exact: true }).click();
  await page.getByRole("heading", { name: "Agents", level: 1, exact: true }).waitFor();
  await page.getByRole("tab", { name: "Ask", exact: true }).click();
  const choose = prefix => page.getByRole("button", { name: new RegExp(prefix) }).click();
  const question = page.getByPlaceholder("What changed?");
  await choose("alpha-thre");
  await question.fill("Unsent alpha draft");
  await choose("beta-threa");
  assert.equal(await question.inputValue(), "", "no cross-session draft");
  await question.fill("Unsent beta draft");
  await page.getByRole("textbox", { name: "Project directory" }).fill("/fixture/alpha");
  await page.getByRole("button", { name: "Show sessions" }).click();
  await page.getByText("Ask about /fixture/alpha", { exact: true }).waitFor();
  assert.equal(await question.inputValue(), "", "no cross-project draft");
  await choose("alpha-thre");
  await question.fill("Private alpha question");
  await page.getByRole("button", { name: "Ask privately" }).click();
  await page.waitForFunction(() => window.finishPrivate !== undefined);
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await page.waitForFunction(() => window.privateRequests.length === 2);
  await page.evaluate(() => window.finishPrivate({ answer: "Stale private answer" }));
  await change("Second");
  assert.equal(await page.getByText("Stale private answer").count(), 0);
  const privateRequests = await page.evaluate(() => window.privateRequests);
  assert.deepEqual(privateRequests, [
    {
      op: "query", provider: "codex", project: "/fixture/alpha", session_id: "alpha-thread",
      request_id: privateRequests[0].request_id, question: "Private alpha question",
    },
    { op: "cancel", request_id: privateRequests[0].request_id },
  ]);
  assert.equal(await page.evaluate(() => window.deliveries.length), 2, "private query never sends a room message");
  assert.deepEqual(await page.evaluate(() => window.unexpected), []);
  assert.deepEqual(errors, []);
  console.log("Workspace message, attribution and room boundaries passed");
} finally {
  await browser.close();
}
