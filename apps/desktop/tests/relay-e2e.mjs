// CHROMIUM=/path/to/chrome node apps/desktop/tests/relay-e2e.mjs
// Real Chromium, static release bundle and a separate relay on ephemeral
// loopback ports. No public service, network mocks, room logs or saved traces.
import assert from "node:assert/strict";
import { once } from "node:events";
import { mkdtemp, readFile, readdir, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { extname, join, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";
import { build } from "vite";
import { createRelayServer } from "../../../scripts/relay-server.mjs";

const marker = "OnlyVisibleInPigeon";
const secrets = new Set([marker]);
const totals = new Map();
const count = (op) => totals.get(op) ?? 0;
let stage = "launch";
const failures = new Set();
let appOrigin, relayOrigin, relay, browser;
const dist = await mkdtemp(join(tmpdir(), "pigeon-relay-test-"));
const files = new Map();
const app = createServer((req, res) => {
  const asset = files.get(req.url);
  if (!asset || req.method !== "GET") {
    failures.add("unexpected static request");
    res.writeHead(404).end();
    return;
  }
  res.writeHead(200, {
    "Content-Type": asset.mime,
    "Cache-Control": "no-store",
    "X-Content-Type-Options": "nosniff",
  }).end(asset.bytes);
});

async function listen(server) {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  return "http://127.0.0.1:" + server.address().port;
}

async function launch() {
  appOrigin = await listen(app);
  relay = createRelayServer({ appOrigin });
  relay.on("request", inspect);
  relayOrigin = await listen(relay);
  assert.notEqual(relayOrigin, appOrigin);
  process.env.VITE_PIGEON_RELAY_ORIGIN = relayOrigin;
  await build({
    configFile: fileURLToPath(new URL("../vite.relay.config.mjs", import.meta.url)),
    build: { outDir: dist },
    logLevel: "warn",
  });
  const types = {
    ".html": "text/html", ".svg": "image/svg+xml", ".js": "text/javascript",
    ".css": "text/css", ".woff2": "font/woff2", ".png": "image/png",
  };
  for (const path of await readdir(dist, { recursive: true })) {
    const mime = types[extname(path)];
    if (!mime) continue;
    const url = path === "index.html" ? "/" : "/" + path.split(sep).join("/");
    files.set(url, { mime, bytes: await readFile(join(dist, path)) });
  }
  browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
}

// Only count operations. Never include bodies, keys, pins or links in errors.
function inspect(req) {
  if (req.headers.origin !== appOrigin || req.headers.cookie ||
      (req.headers.referer && req.headers.referer !== appOrigin + "/")) failures.add("request origin or metadata");
  if (!/^\/api\/[a-z]+$/.test(req.url)) failures.add("API URL");
  if (req.method === "OPTIONS") return;
  const op = req.url.slice(5);
  totals.set(op, count(op) + 1);
  let raw = "";
  req.on("data", chunk => { raw += chunk; });
  req.on("end", () => {
    try {
      const body = JSON.parse(raw);
      const headers = JSON.stringify(req.headers);
      for (const v of secrets) {
        if (headers.includes(v) || raw.includes(v)) failures.add("plaintext in request");
      }
      if (op === "create" && body.mode !== "relay") failures.add("wrong create mode");
      if (op !== "send") return;
      const box = Buffer.from(body.box, "base64url");
      if (Object.keys(body).sort().join() !== "box,to" || box.length < 28) failures.add("unexpected envelope");
      for (const v of secrets) {
        if (box.includes(v) || (v !== marker && box.includes(Buffer.from(v, "base64url")))) failures.add("plaintext in packet");
      }
    } catch {
      failures.add("malformed request");
    }
  });
}

const button = (page, name) => page.getByRole("button", { name, exact: true });
const field = (page, label) => page.getByLabel(label, { exact: true });
const draft = page => field(page, "Message #general");
const invite = page => field(page, "Invite code");
const log = page => page.getByRole("log");

async function visit(fragment = "", mobile = false) {
  const page = await browser.newPage({
    viewport: mobile ? { width: 375, height: 720 } : { width: 1220, height: 800 },
  });
  page.setDefaultTimeout(12000);
  page.on("pageerror", () => failures.add("page error"));
  page.on("websocket", () => failures.add("unexpected websocket"));
  await page.context().route("**/*", route => {
    const url = new URL(route.request().url());
    if ((url.origin === appOrigin || url.origin === relayOrigin) && !url.search && !url.hash)
      return route.continue();
    failures.add("unexpected network request");
    return route.abort();
  });
  await page.goto(appOrigin + "/" + fragment);
  return page;
}

async function ephemeral(page) {
  assert.equal(await page.evaluate(async () =>
    localStorage.length + sessionStorage.length + (await indexedDB.databases()).length
    + (await caches.keys()).length + (await navigator.serviceWorker.getRegistrations()).length
  ), 0);
  assert.equal((await page.context().cookies()).length, 0);
  assert.equal(new URL(page.url()).hash, "");
}

async function inaccessible(page) {
  assert.equal(await draft(page).count(), 0);
  assert.equal(await log(page).count(), 0);
}

async function ended(page) {
  await button(page, "Start over").waitFor({ timeout: 40000 });
  await inaccessible(page);
  await ephemeral(page);
}

async function create(humanOnly = false) {
  stage = "create";
  const owner = await visit();
  await field(owner, "Display name").fill("/not-a-name");
  assert(await button(owner, "Create a room").isDisabled());
  await field(owner, "Display name").fill("Arjun");
  if (humanOnly) await field(owner, "Human-only room").check();
  await button(owner, "Create a room").click();
  await button(owner, "Reveal invite").waitFor();
  return owner;
}

async function request(owner, linked) {
  stage = "invite";
  const summary = owner.locator("details:not([open]) summary");
  if (await summary.isVisible()) await summary.click();
  await button(owner, "Reveal invite").click();
  const code = await invite(owner).inputValue();
  assert.match(code, /^(?:relay02|human02)(?:\.[\w-]{43}){4}$/);
  secrets.add(code.split(".").at(-1));
  const ownerPin = await field(owner, "Your pin").inputValue();
  const before = count("join");
  let fragment = "";
  if (linked) {
    await owner.context().grantPermissions(["clipboard-read", "clipboard-write"], { origin: appOrigin });
    await owner.bringToFront();
    await button(owner, "Copy invite link").click();
    await owner.getByText(/Link copied/).waitFor();
    const link = await owner.evaluate(() => navigator.clipboard.readText());
    assert.equal(link, appOrigin + "/#join=" + code);
    fragment = new URL(link).hash;
    await owner.evaluate(() => navigator.clipboard.writeText(""));
  }
  const guest = await visit(fragment, true);
  if (linked) {
    assert.equal(await invite(guest).inputValue(), code);
    await ephemeral(guest);
  } else {
    await button(guest, "Join a room").click();
    await invite(guest).fill("incomplete");
    assert(await button(guest, "Request to join").isDisabled());
    await guest.getByRole("alert").waitFor();
    await invite(guest).fill(code);
  }
  assert.equal(count("join"), before);
  await button(guest, "Request to join").click();
  const guestPin = await field(guest, "Your pin").inputValue();
  assert.equal(count("join"), before + 1);
  assert.notEqual(guestPin, ownerPin);
  for (const pin of [guestPin, ownerPin]) assert.match(pin, /^[a-f0-9]{64}$/);
  await field(owner, "Guest pin").waitFor();
  await inaccessible(guest);
  return { guest, guestPin, ownerPin, code };
}

const mismatch = pin => (pin.startsWith("0") ? "1" : "0") + pin.slice(1);
async function blocked() {
  const owner = await create();
  const { guest, guestPin, ownerPin } = await request(owner, false);
  stage = "incorrect pins";
  const before = count("approve");
  await field(guest, "Host pin").fill(ownerPin.slice(1));
  assert(await button(guest, "Verify host").isDisabled());
  await field(guest, "Host pin").fill(mismatch(ownerPin));
  await button(guest, "Verify host").click();
  await guest.getByText(/Pin not verified/).waitFor();
  await field(owner, "Guest pin").fill(mismatch(guestPin));
  await button(owner, "Approve guest").click();
  await owner.getByText(/Pin not verified/).waitFor();
  await inaccessible(guest);
  stage = "decline";
  await button(owner, "Decline").click();
  await ended(guest);
  assert.equal(count("approve"), before);
  await guest.close();
  await owner.close();
}

async function admit(owner, linked) {
  const { guest, guestPin, ownerPin, code } = await request(owner, linked);
  stage = "manual approval";
  const before = count("approve");
  await field(guest, "Host pin").fill(ownerPin);
  await button(guest, "Verify host").click();
  await inaccessible(guest);
  await field(owner, "Guest pin").fill(guestPin);
  await button(owner, "Approve guest").click();
  await Promise.all([draft(guest).waitFor(), draft(owner).waitFor()]);
  assert.equal(count("approve"), before + 1);
  assert(await guest.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  return { guest, code };
}

async function exchange(sender, recipient, text, click = false) {
  stage = text;
  const body = marker + " " + text + " മലയാളം";
  const box = draft(sender);
  const seen = log(recipient).getByText(body);
  const before = count("send");
  await box.fill(body);
  await box.press("Shift+Enter");
  await box.pressSequentially(":wave:");
  assert.equal(await box.inputValue(), body + "\n👋");
  assert.equal(await seen.count(), 0);
  if (click) await button(sender, "Send").click();
  else await box.press("Enter");
  await seen.waitFor();
  assert.equal(await seen.textContent(), body + "\n👋");
  assert(count("send") > before);
  assert.equal(await box.inputValue(), "");
}

async function replay(code) {
  stage = "already used invite";
  const page = await visit("#join=" + code);
  const before = count("join");
  await button(page, "Request to join").click();
  await page.getByRole("alert").waitFor();
  assert.equal(count("join"), before + 1);
  await inaccessible(page);
  await ephemeral(page);
  await page.close();
}

async function conversation() {
  const owner = await create();
  const { guest, code } = await admit(owner, true);
  await replay(code);
  stage = "draft constraints";
  await draft(guest).fill("   ");
  assert(await button(guest, "Send").isDisabled());
  await draft(guest).fill("👋".repeat(1025));
  await guest.getByRole("alert").waitFor();
  assert(await button(guest, "Send").isDisabled());
  await exchange(owner, guest, "from host");
  await exchange(guest, owner, "from guest", true);
  stage = "sender and receipt layout";
  for (const width of [375, 700, 1220]) {
    await guest.setViewportSize({ width, height: 720 });
    const valid = await log(guest).locator("article").evaluateAll(rows =>
      rows.length >= 2 && rows.some(row => row.querySelector("small")) &&
      rows.every(row => {
        const body = row.querySelector("div").getBoundingClientRect();
        const labels = row.querySelectorAll("strong, small");
        return body.width >= row.clientWidth - 50 &&
          row.scrollWidth <= row.clientWidth && labels.length > 0 &&
          [...labels].every(label =>
            label.getClientRects().length === 1 &&
            Math.abs(label.getBoundingClientRect().left - body.left) < 1);
      }));
    assert(valid, "sender or receipt constrained to avatar column");
  }
  await Promise.all([ephemeral(owner), ephemeral(guest)]);
  stage = "signed human request without a companion";
  await draft(guest).fill("@Arjun plain text");
  await draft(guest).press("Enter");
  await log(owner).getByText("@Arjun plain text").waitFor();
  assert.equal(await log(owner).getByText("Your pigeon was asked").count(), 0);
  const picker = field(guest, "Ask a pigeon");
  await draft(guest).fill("@Arjun");
  assert.equal((await picker.textContent()).trim(), "@ Ask a pigeon");
  await draft(guest).fill("");
  await draft(guest).pressSequentially("@Ar");
  await guest.getByRole("listbox", {name:"Teammates"}).waitFor();
  await draft(guest).press("Escape");
  assert.equal((await picker.textContent()).trim(), "@ Ask a pigeon");
  await draft(guest).pressSequentially("j");
  await draft(guest).press("ArrowDown");
  await draft(guest).press("Enter");
  assert.equal(await draft(guest).inputValue(), "");
  assert.equal((await picker.textContent()).trim(), "@Arjun");
  await draft(guest).fill("What changed?");
  await draft(guest).press("Enter");
  await log(owner).getByText("Your pigeon was asked").waitFor();
  await log(owner).getByText(/Agent offline/).waitFor();
  assert.equal(await field(owner, "Activation code").count(), 0);
  assert.equal(await button(guest, "Decline request").count(), 0);
  await button(owner, "Decline request").click();
  await log(owner).getByText("Declined locally").waitFor();
  stage = "cancel and end room";
  await button(owner, "End room").click();
  await button(owner, "Cancel").click();
  await draft(owner).waitFor();
  await button(owner, "End room").click();
  await button(owner, "End room for everyone").click();
  await ended(guest);
  await inaccessible(owner);
  await button(guest, "Start over").click();
  await button(guest, "Create a room").waitFor();
  await guest.reload();
  await button(guest, "Create a room").waitFor();
  assert.equal(await guest.getByText(marker, { exact: false }).count(), 0);
  await guest.close();
  await owner.close();
}

async function closeTab() {
  const owner = await create(true);
  const { guest, code } = await admit(owner, true);
  stage = "immutable human-only room";
  assert(code.startsWith("human02."));
  for (const page of [owner, guest]) {
    await page.getByText(/Human-only room · Agent requests disabled/).waitFor();
    assert.equal(await field(page, "Ask a pigeon").count(), 0);
    assert.equal(await button(page, "Resume pigeon").count(), 0);
    assert.equal(await button(page, "Pause pigeon").count(), 0);
    assert.equal(await field(page, "Human-only room").count(), 0);
  }
  await draft(guest).pressSequentially("@Arjun");
  assert.equal(await guest.getByRole("listbox", {name:"Teammates"}).count(), 0);
  await draft(guest).press("Enter");
  await log(owner).getByText("@Arjun", {exact:true}).waitFor();
  assert.equal(await log(owner).getByText("Your pigeon was asked").count(), 0);
  stage = "host tab closes";
  console.log("Relay: host tab closes");
  await owner.close();
  await ended(guest);
  await guest.close();
}

async function disconnect() {
  const owner = await create();
  const { guest: a } = await admit(owner, false);
  const { guest: b } = await admit(owner, true);
  await exchange(a, b, "between guests");
  stage = "host loses network";
  console.log("Relay: two guests exchanged messages, simulating loss of host network");
  const polls = count("poll");
  // Cut only the owner's network. No close request and no fake clocks:
  // service and both other browser contexts remain online.
  await owner.context().setOffline(true);
  await Promise.all([ended(a), ended(b)]);
  assert(count("poll") > polls + 2);
  await Promise.all([owner.close(), a.close(), b.close()]);
}

try {
  await launch();
  await blocked();
  console.log("Relay: invalid code, two pin mismatches and decline kept chat locked");
  await conversation();
  console.log("Relay: single-use invite, approval, mobile + desktop chat and end room passed");
  await closeTab();
  await disconnect();
  console.log("Relay: tab closure and host network loss ended guest access");
  await browser.close();
  browser = undefined;
  assert.equal(failures.size, 0);
  console.log("Relay: cross-origin routing, opaque messages and empty browser storage passed");
} catch (error) {
  // Do not print Playwright call logs: fields can contain private invitations.
  const line = error.stack?.match(/relay-e2e\.mjs:(\d+)/u)?.[1];
  console.error("Failed at", stage, [...failures], error.name, "line", line, "operations", Object.fromEntries(totals));
  process.exitCode = 1;
} finally {
  await browser?.close();
  for (const server of [relay, app]) {
    server?.close();
    server?.closeAllConnections();
  }
  await rm(dist, { recursive: true, force: true });
}
