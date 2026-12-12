// Keep the retired sample's safety cases at the actual workspace IPC boundary.
// Intercept all browser resources. No real peer, daemon or provider is contacted.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { fileURLToPath } from "node:url";

const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
try {
  const page = await browser.newPage({ serviceWorkers: "block" });
  const origin = "https://fixture.invalid";
  const errors = [];
  page.setDefaultTimeout(10_000);
  page.on("pageerror", e => errors.push(e.message));
  await page.route("**/*", route => {
    const { origin: host, pathname } = new URL(route.request().url());
    if (host === origin && /^\/(?:index\.html|pigeon\.svg|assets\/[\w-]+\.(?:js|css))$/.test(pathname))
      return route.fulfill({ path: fileURLToPath(new URL("../dist" + pathname, import.meta.url)) });
    errors.push("unexpected request");
    return route.abort();
  });
  await page.addInitScript(() => {
    const members = [
      { name: "Me", id: "self", mine: true },
      { name: "Mira", id: "recipient" },
      { name: "Mira", id: "guest", guest: true },
    ];
    window.deliveries = [];
    window.unexpected = [];
    window.__TAURI_INTERNALS__ = {
      async invoke(cmd, { request: q }) {
        if (cmd === "workspace") {
          switch (q.op) {
            case "status": return { name: "Me" };
            case "ask_inbox": return [];
            case "rooms": return ["First", "Second"].map(id =>
              ({ name: id, id, state: "open", owner: true, members, pending: [] }));
            case "tail": return q.room === "First" ? [{
              name: "Mira", id: "one", author: "recipient", kind: "pigeon", at: 10,
              text: "<img src=https://example.invalid/> @Mira",
            }] : [];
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
  assert.deepEqual(await page.evaluate(() => window.unexpected), []);
  assert.deepEqual(errors, []);
  console.log("Workspace message, attribution and room boundaries passed");
} finally {
  await browser.close();
}
