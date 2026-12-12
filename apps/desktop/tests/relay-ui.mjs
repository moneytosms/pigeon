// Run the real static build from memory. No network, tokens or deployed app.
// The separate relay-e2e test exercises actual connections and message flow.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { build } from "vite";
import { chromium } from "playwright-core";
import config from "../vite.relay.config.mjs";

const root = "https://app.example.test";
const path = "/preview/pigeon/";
const endpoint = "https://relay.example.test:7443";
const code = "relay02." + Array(4).fill("a".repeat(43)).join(".");
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
const original = process.env.VITE_PIGEON_RELAY_ORIGIN;
try {
  for (const relay of ["", root, endpoint]) {
    process.env.VITE_PIGEON_RELAY_ORIGIN = relay;
    const { output } = await build({
      ...config(),
      configFile: false,
      logLevel: "error",
      build: { write: false },
    });
    const files = new Map(
      output.map((f) => [
        path + f.fileName,
        f.type === "asset" ? f.source : f.code,
      ]),
    );
    files.set(
      path + "pigeon.svg",
      await readFile(new URL("../public/pigeon.svg", import.meta.url)),
    );
    const html = files.get(path + "index.html");
    assert.equal(html.match(/connect-src ([^;]+);/)?.[1], relay || "'none'");
    const page = await browser.newPage({
      serviceWorkers: "block",
      viewport: { width: 320, height: 568 },
    });
    page.setDefaultTimeout(5_000);
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    await page.route("**/*", (route) => {
      const url = new URL(route.request().url());
      const name = url.pathname === path ? path + "index.html" : url.pathname;
      if (url.origin !== root || !files.has(name)) {
        errors.push("Unexpected network request");
        return route.abort();
      }
      return route.fulfill({
        body: files.get(name),
        contentType: name.endsWith(".js")
          ? "text/javascript"
          : name.endsWith(".css")
            ? "text/css"
            : name.endsWith(".svg")
              ? "image/svg+xml"
              : "text/html",
      });
    });
    const button = (name) => page.getByRole("button", { name, exact: true });
    const invite = page.getByLabel("Invite code", { exact: true });
    const open = async (suffix) => {
      await page.goto("about:blank");
      await page.goto(root + path + suffix);
      await page.getByRole("heading").first().waitFor();
      assert.equal(page.url(), root + path);
      assert(
        await page.evaluate(() =>
          [...document.querySelectorAll("main, body")].every(
            (el) => el.scrollWidth <= el.clientWidth,
          ),
        ),
      );
    };
    await open("#join=" + code);
    if (relay !== endpoint) {
      await page.getByRole("heading", { name: "Relay unavailable" }).waitFor();
      assert.equal(await page.getByRole("button").count(), 0);
      assert.equal(await invite.count(), 0);
    } else {
      assert.equal(await invite.inputValue(), code);
      assert(await button("Request to join").isEnabled());
      await button("Back").click();
      await button("Join a room").click();
      assert.equal(await invite.inputValue(), "");
      await invite.fill(code.replace("relay02", "pigeon1"));
      assert(await button("Request to join").isDisabled());
      for (const suffix of [
        "#join=bad",
        "#join=" + code.replace("relay02", "pigeon1"),
        "?relay=x#join=" + code,
      ]) {
        await open(suffix);
        await page
          .getByRole("heading", { name: "Check the invitation" })
          .waitFor();
        assert.equal(await invite.count(), 0);
      }
      await button("Start over").click();
      await button("Create a room").waitFor();
      files.set("/wrapper.html", "<!doctype html><body></body>");
      await page.goto(root + "/wrapper.html");
      await page.evaluate(
        (src) => {
          const frame = document.createElement("iframe");
          frame.src = src;
          document.body.appendChild(frame);
        },
        root + path + "#join=" + code,
      );
      await page
        .frameLocator("iframe")
        .getByRole("heading", { name: "Check the invitation" })
        .waitFor();
      assert.equal(
        await page.frameLocator("iframe").getByRole("button").count(),
        0,
      );
    }
    assert.equal(
      await page.evaluate(() => localStorage.length + sessionStorage.length),
      0,
    );
    assert.deepEqual(errors, []);
    await page.close();
  }
  console.log(
    "Relay UI passed: inert and same-origin builds, nested invite, mobile layout, consent, frame refusal, no relay calls.",
  );
} finally {
  if (original === undefined) delete process.env.VITE_PIGEON_RELAY_ORIGIN;
  else process.env.VITE_PIGEON_RELAY_ORIGIN = original;
  await browser.close();
}
