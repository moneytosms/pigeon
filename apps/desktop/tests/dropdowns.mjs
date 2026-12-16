// Shared dropdowns in the built UI: themed list, usable inside a modal
// dialog, and Enter picks an option without reopening the list.
import assert from "node:assert/strict";
import { chromium } from "playwright-core";
import { fileURLToPath } from "node:url";

const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
try {
  const page = await browser.newPage({ serviceWorkers: "block" });
  const origin = "https://fixture.invalid";
  const errors = [];
  page.setDefaultTimeout(10_000);
  page.on("pageerror", (e) => errors.push(e.message));
  await page.route("**/*", (route) => {
    const { origin: host, pathname } = new URL(route.request().url());
    if (host === origin && /^\/(?:index\.html|pigeon\.svg|assets\/[\w-]+\.(?:js|css|svg|png))$/.test(pathname))
      return route.fulfill({ path: fileURLToPath(new URL("../dist" + pathname, import.meta.url)) });
    return route.abort();
  });
  await page.addInitScript(() => {
    window.__TAURI_INTERNALS__ = {
      async invoke(cmd, { request: q }) {
        if (cmd !== "workspace") throw Error("unexpected");
        switch (q.op) {
          case "status": return { name: "Me" };
          case "notify_settings": return { enabled: true, preview: false, muted: [] };
          case "room_extend": return {};
          case "rooms": return [];
          case "tail": return [];
          case "ask_inbox": return [];
          case "watch": return { agents: [], folders: [], timeline: [], counts: {}, needs_you: 0, sprites: [], colors: [], now: 0 };
          default: throw "invalid_request";
        }
      },
    };
  });
  await page.goto(origin + "/index.html");
  await page.getByRole("button", { name: "Create a room" }).first().click();
  const dialog = page.getByRole("dialog", { name: "New room" });
  await dialog.waitFor();
  assert.equal(
    await page.evaluate(() => document.activeElement?.tagName),
    "INPUT",
    "a sheet with a field opens with that field focused, not Close",
  );
  const trigger = dialog.getByRole("button", { name: "Room ends" });

  // Mouse: the list opens inside the modal dialog and takes the click.
  await trigger.click();
  const list = page.getByRole("listbox", { name: "Room ends" });
  await list.waitFor();
  assert.ok(await list.evaluate((l) => !!l.closest("dialog[open]")), "list mounts in the open dialog");
  const look = await list.evaluate((l) => {
    const s = getComputedStyle(l);
    return { bg: s.backgroundColor, color: s.color };
  });
  assert.notEqual(look.bg, "rgba(0, 0, 0, 0)", "list has the theme surface");
  const [r, g, b] = look.color.match(/\d+/g).map(Number);
  assert.ok(r + g + b > 450, `list text is readable on dark: ${look.color}`);
  const options = list.getByRole("option");
  const second = (await options.nth(1).textContent()).trim();
  await options.nth(1).click();
  await list.waitFor({ state: "detached" });
  assert.equal((await trigger.textContent()).trim(), second);

  // Keyboard: Enter opens, Enter picks, and the list stays closed.
  await trigger.focus();
  await page.keyboard.press("Enter");
  await list.waitFor();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await list.waitFor({ state: "detached" });
  await page.waitForTimeout(300);
  assert.equal(await list.count(), 0, "Enter does not reopen the list");
  assert.notEqual((await trigger.textContent()).trim(), second);
  assert.deepEqual(errors, []);
  console.log("Dropdown theme, dialog and keyboard checks passed");
} finally {
  await browser.close();
}
