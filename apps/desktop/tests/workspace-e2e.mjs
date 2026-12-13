// Real owner IPC and loopback web, with disposable local notes and no provider.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtemp, readFile, rm, stat } from "node:fs/promises";
import { createConnection } from "node:net";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { chromium } from "playwright-core";

const home = await mkdtemp("/tmp/pgn-web-");
const state = join(home, "state");
const env = { PATH: process.env.PATH, HOME: home, PIGEON_HOME: state };
const bin = resolve(process.argv[2] ?? "target/debug/pigeon");
const cli = (...args) =>
  JSON.parse(execFileSync(bin, ["--json", ...args], { env, timeout: 10_000 })).data;
let browser, lease;
try {
  cli("daemon", "start");
  lease = createConnection(join(state, "daemon.sock"));
  lease.setEncoding("utf8");
  const data = await new Promise((done, reject) => {
    let line = "";
    lease.setTimeout(5000, () => reject(Error("Owner lease did not respond")));
    lease.on("error", reject);
    lease.once("end", () => reject(Error("Owner lease closed")));
    lease.on("data", chunk => {
      line += chunk;
      if (line.includes("\n")) {
        try {
          const reply = JSON.parse(line.split("\n")[0]);
          assert.equal(reply.ok, true);
          done(reply.data);
        } catch (err) {
          reject(err);
        }
      }
    });
    lease.on("connect", () => lease.write('{"op":"web_start"}\n'));
  });
  lease.setTimeout(0);
  assert.match(data.launcher, /^[0-9a-f]{64}$/);
  const launcher = join(state, "browser-" + data.launcher + ".html");
  assert.equal((await stat(launcher)).mode & 0o777, 0o600);
  const document = await readFile(launcher, "utf8");
  const address = document.match(/http:\/\/127\.0\.0\.1:\d+\//)?.[0];
  assert(address, "expect a loopback launcher");
  async function status(headers) {
    return (await fetch(address + "api", {
      method: "POST",
      headers: { "Content-Type": "application/json", ...headers },
      body: '{"op":"status"}',
    })).status;
  }
  assert.equal(await status({}), 403);
  assert.equal(await status({ Origin: "https://fixture.invalid" }), 403);

  browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
  const page = await browser.newPage({ serviceWorkers: "block" });
  page.setDefaultTimeout(8000);
  const errors = [];
  page.on("pageerror", err => errors.push(err.name));
  await page.goto(pathToFileURL(launcher).href);
  await page.getByLabel("Display name").fill("Mira");
  await page.getByRole("button", { name: "Continue" }).click();
  assert.equal(page.url(), address, "the launch code must not stay in the address bar");
  const composer = page.getByRole("textbox", { name: "Message", exact: true });
  await composer.fill("From the browser 🕊");
  await composer.press("Shift+Enter");
  await composer.pressSequentially("second line");
  await composer.press("Enter");
  await page.locator("article.own").filter({ hasText: "second line" }).waitFor();
  const notes = cli("tail");
  assert.equal(notes.at(-1).text, "From the browser 🕊\nsecond line");
  assert.equal(cli("status").name, "Mira");

  cli("send", "From the CLI");
  await page.locator("article.own").filter({ hasText: "From the CLI" }).waitFor();
  assert.deepEqual(await page.evaluate(() => [localStorage.length, sessionStorage.length]), [0, 0]);
  await assert.rejects(stat(launcher), { code: "ENOENT" });
  const copied = await browser.newPage();
  await copied.goto(address);
  await copied.getByText("Pigeon is offline").waitFor();
  assert.equal(await copied.locator("article").count(), 0);
  lease.destroy();
  await page.getByText("Connection lost. Reconnecting…").waitFor();
  assert.deepEqual(errors, []);
  console.log("Real daemon: browser onboarding, CLI round trip and lease revocation passed");
} finally {
  lease?.destroy();
  await browser?.close();
  try { cli("daemon", "stop"); } catch {}
  await rm(home, { recursive: true, force: true });
}
