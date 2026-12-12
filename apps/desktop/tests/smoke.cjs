// Run against the production preview. See README for prerequisites.
const { chromium } = require("playwright-core");
const assert = require("node:assert/strict");
module.exports = (async () => {
  const bundled = process.env.SPARTICUZ ? require("@sparticuz/chromium") : null;
  const browser = await chromium.launch(
    bundled
      ? { args: bundled.args, executablePath: await bundled.executablePath() }
      : { executablePath: process.env.CHROMIUM },
  );
  try {
    const p = await browser.newPage({ viewport: { width: 1366, height: 768 } });
    p.setDefaultTimeout(8000);
    const errors = [];
    p.on("pageerror", (e) => errors.push(e.message));
    p.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text());
    });
    await p.route("**/*", async (route) => {
      if (new URL(route.request().url()).origin === "http://127.0.0.1:4203")
        return route.continue();
      errors.push("Unexpected nonlocal request");
      await route.abort();
    });
    await p.clock.install({ time: new Date("2030-06-01T12:00:00Z") });
    await p.goto("http://127.0.0.1:4203/");
    const button = (name) =>
      p.getByRole("button", { name, exact: true }).first().click();
    const field = p.locator("textarea");
    await field.waitFor();
    if (process.env.SHOTS)
      await p.screenshot({ path: process.env.SHOTS + "wide.png" });
    await field.pressSequentially("@Ar");
    await p.getByRole("option", { name: "Arjun" }).waitFor();
    // Type across a controlled paint boundary. A deferred caret reset used
    // to move the remaining characters ahead of the first one.
    await p.clock.pauseAt(new Date("2030-06-01T12:01:00Z"));
    await field.press("Enter");
    await field.press("u");
    await p.clock.runFor(32);
    await field.pressSequentially("pdate?");
    assert.equal(await field.inputValue(), "@Arjun update?");
    await p.clock.resume();
    await field.press("Shift+Enter");
    await field.pressSequentially(":wave:");
    assert.equal(await field.inputValue(), "@Arjun update?\n👋");
    await field.press("Enter");
    await p.getByText("update?", { exact: false }).last().waitFor();
    assert.equal(await p.locator("mark").count(), 2);
    await field.pressSequentially("@Ar");
    await field.press("Enter");
    await field.pressSequentially(":thu");
    await field.press("Enter");
    assert.equal(await field.inputValue(), "@Arjun 👍");
    await field.press("Enter");
    assert.equal(await p.locator("mark").count(), 3);
    await field.fill('<img src="https://example.invalid/">');
    await field.press("Enter");
    assert.equal(await p.locator("img").count(), 0);
    await field.fill("draft one");
    await field.press("Alt+ArrowDown");
    assert.equal(await field.inputValue(), "");
    await field.press("Alt+ArrowUp");
    assert.equal(await field.inputValue(), "draft one");
    await field.press("Control+f");
    await p.getByRole("searchbox").fill("API contract");
    await p.locator(".result").first().click();
    await p.locator(".jump").waitFor();
    await button("Pins");
    await p.keyboard.press("Escape");
    await button("New room");
    await p.getByLabel("Room name").fill("Local");
    await button("Create room");
    await p.getByText("Start the conversation.").waitFor();
    await p.keyboard.press("Control+,");
    await p.getByRole("checkbox", { name: "Paper theme" }).check();
    assert(await p.locator(".app.paper").isVisible());
    assert.equal(await p.getByRole("checkbox", { name: "Light theme" }).isChecked(), false);
    await p.getByRole("checkbox", { name: "Light theme" }).check();
    assert(await p.locator(".app.light").isVisible());
    assert.equal(await p.locator(".app.paper").count(), 0);
    await p.getByRole("checkbox", { name: "Paper theme" }).check();
    await p.keyboard.press("Escape");
    for (const [width, height] of [
      [1030, 660],
      [820, 600],
      [680, 480],
      [340, 240],
    ]) {
      await p.setViewportSize({ width, height });
      assert(await p.evaluate(() => document.body.scrollWidth <= innerWidth));
      if (width < 760) {
        await button("Channels");
        await p.getByRole("dialog").waitFor();
        assert(
          await p.evaluate(
            () =>
              document.querySelector("dialog").scrollWidth <=
              document.querySelector("dialog").clientWidth,
          ),
        );
        await button("Settings");
        await p.keyboard.press("Escape");
      }
      if (process.env.SHOTS)
        await p.screenshot({ path: process.env.SHOTS + width + ".png" });
    }
    // A local snapshot is deliberately not an interactive room. Supply only a
    // synthetic startup fixture; this is not a Tauri IPC or keychain test.
    await p.addInitScript(() => {
      window.__PIGEON_SNAPSHOT__ = btoa(JSON.stringify({
        version: 1, channel: "backend", expires: Math.floor(Date.now() / 1000) + 60,
        messages: ["first note", "<img src=not-a-resource>"],
      }));
    });
    await p.reload();
    const search = p.getByRole("searchbox", { name: "Find in snapshot" });
    await search.waitFor();
    assert.equal(await p.locator("textarea, img").count(), 0);
    assert.equal(await p.locator("article").count(), 2);
    assert.equal(await p.evaluate(() => Object.hasOwn(window, "__PIGEON_SNAPSHOT__")), false);
    if (process.env.SHOTS)
      await p.screenshot({ path: process.env.SHOTS + "snapshot.png" });
    assert(await p.evaluate(() => document.body.scrollWidth <= innerWidth));
    await p.keyboard.press("Control+f");
    assert(await search.evaluate((node) => document.activeElement === node));
    await search.fill("first");
    await p.getByText("1 of 2 shown").waitFor();
    assert.equal(await p.locator("article").count(), 1);
    await search.press("Escape");
    await p.getByText("2 of 2 shown").waitFor();
    await p.clock.fastForward(61_000);
    await p.getByText("This snapshot is unavailable or has expired.", {
      exact: true,
    }).waitFor();
    assert.equal(await p.locator("article, input, textarea").count(), 0);
    assert.deepEqual(errors, []);
    console.log("Desktop demo smoke passed");
  } finally {
    await browser.close();
  }
})();
