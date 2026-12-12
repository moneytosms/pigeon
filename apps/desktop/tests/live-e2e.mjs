// pnpm build:live && CHROMIUM=/path/to/chrome node apps/desktop/tests/live-e2e.mjs
// Real Chromium profiles and loopback service. No native bridge, fake transport,
// provider, saved credentials, tracing, screenshots or dumps of private fields.
import assert from "node:assert/strict";
import { once } from "node:events";
import { chromium } from "playwright-core";
import { createLiveServer } from "../../../scripts/live-server.mjs";

let origin;
const marker = "PigeonVisibleOnlyInChat";
let offset = 0;
const service = createLiveServer({ now: () => Date.now() + offset });
let packets = 0, violations = 0;
const secrets = new Set();
const apiCounts = new Map();
const count = (op) => apiCounts.get(op) ?? 0;
service.on("request", (req) => {
  if (!req.url.startsWith("/api/")) return;
  const op = req.url.slice(5);
  apiCounts.set(op, count(op) + 1);
  let raw = "";
  req.on("data", (chunk) => { raw += chunk; });
  req.on("end", () => {
    if ([marker, "a=fingerprint:", ...secrets].some(s => raw.includes(s))) violations++;
    if (op === "send") {
      const body = JSON.parse(raw);
      const decoded = Buffer.from(body.box, "base64url");
      if (Object.keys(body).sort().join() !== "box,to" || decoded.length < 28 ||
          decoded.includes(marker) || decoded.includes("a=fingerprint:")) violations++;
      packets++;
    }
  });
});
let browser;
let stage;
const button = (p, name) => p.getByRole("button", { name, exact: true });
const field = (p, label) => p.getByLabel(label, { exact: true });
const input = p => field(p, "Message #general");
const ended = p => button(p,"Start over").waitFor();

async function visit(mode) {
  const p = await browser.newPage({ serviceWorkers: "block" });
  p.setDefaultTimeout(16000);
  p.on("pageerror", () => violations++);
  await p.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.origin === origin && !url.search && !url.hash) return route.continue();
    violations++;
    return route.abort();
  });
  await p.goto(origin);
  await button(p, mode).click();
  return p;
}

async function create(mode) {
  stage = mode + ": create";
  const owner = await visit(mode);
  await button(owner, "Create a room").click();
  return { owner, mode };
}

async function join({ owner, mode }, action = "accept") {
  stage = mode + ": invitation";
  const summary = owner.locator("details:not([open]) summary");
  if (await summary.isVisible()) await summary.click();
  await button(owner, "Reveal invite").click();
  const code = await field(owner,"Invite code").inputValue();
  const ownerPin = await field(owner,"Your pin").inputValue();
  const secret = code.split(".").at(-1);
  assert(secret.length >= 32);
  secrets.add(secret);
  const guest = await visit(mode);
  await button(guest, "Join a room").click();
  await field(guest, "Invite code").fill(code);
  await button(guest, "Request to join").click();
  stage = mode + ": " + action;
  const guestPin = await field(guest,"Your pin").inputValue();
  assert(guestPin !== ownerPin && /^[a-f0-9]{64}$/.test(guestPin));
  await field(owner, "Guest pin").waitFor();
  assert.equal(await input(guest).count(), 0);
  const approvals = count("approve");
  if (action === "decline") {
    await button(owner,"Decline").click();
  } else {
    const pin = action === "wrong" ? (ownerPin[0] === "0" ? "1" : "0") + ownerPin.slice(1) : ownerPin;
    await field(guest, "Host pin").fill(pin);
    await button(guest, "Verify host").click();
  }
  if (action !== "accept") {
    await ended(guest);
    assert.equal(count("approve"), approvals);
    assert.equal(await input(guest).count(), 0);
    await guest.close();
    await owner.close();
    return;
  }
  await field(owner, "Guest pin").fill(guestPin);
  await button(owner, "Approve guest").click();
  stage = mode + ": open";
  await Promise.all([input(guest).waitFor(),input(owner).waitFor()]);
  assert.equal(count("approve"), approvals + 1);
  return guest;
}

async function exchange(sender, recipient, label) {
  stage = label;
  const text = marker + " " + label;
  const draft = input(sender);
  await draft.fill(text);
  await draft.press("Shift+Enter");
  await draft.pressSequentially(":wave:");
  const body = text + "\n👋";
  assert.equal(await draft.inputValue(), body);
  assert.equal(await recipient.getByRole("log").getByText(text).count(), 0);
  await draft.press("Enter");
  const match = recipient.getByRole("log").getByText(text);
  await match.waitFor();
  assert.equal(await match.textContent(), body);
}

async function tab() {
  const mode = "Tab room";
  await join(await create(mode),"wrong");
  await join(await create(mode),"decline");
  console.log("Tab room: mismatched pin and refusal blocked access");
  const room = await create(mode);
  const before = packets;
  const guest = await join(room);
  assert(packets >= before + 2, "Missing encrypted offer/answer");
  const negotiated = packets;
  await exchange(room.owner, guest, "direct outbound");
  await exchange(guest, room.owner, "direct reply");
  for (const p of [room.owner, guest]) {
    await p.getByText("Delivered", { exact: true }).waitFor();
  }
  assert.equal(packets, negotiated, "Direct chat must not use service mailboxes");
  stage = "Tab room: owner closed";
  await room.owner.close();
  await ended(guest);
  assert.equal(await input(guest).count(), 0);
  await guest.close();
  console.log("Tab room: WebRTC, reciprocal receipts and host shutdown passed");
}

async function server() {
  const mode = "Server room";
  await join(await create(mode), "decline");
  const short = await create(mode);
  const invited = await join(short);
  stage = "Server room: explicit end";
  await button(short.owner, "End room").click();
  await button(short.owner, "End room for everyone").click();
  await ended(invited);
  assert.equal(await input(invited).count(), 0);
  await invited.close();
  await short.owner.close();
  console.log("Server room: decline and explicit shutdown passed");
  const room = await create(mode);
  const first = await join(room);
  const second = await join(room);
  await Promise.all([first, second].map(p => p.getByText(/3 approved/).waitFor()));
  await room.owner.close();
  const before = packets;
  await exchange(first, second, "server after host closed");
  await exchange(second, first, "server reply");
  assert(packets >= before + 2);
  stage = "Server room: service expiry";
  // Advance only the service clock. The clients must observe access loss
  // from the next real poll, not from a simulated browser timer.
  offset += 31 * 60_000;
  await Promise.all([ended(first), ended(second)]);
  for (const p of [first,second]) {
    assert.equal(await input(p).count(), 0);
    assert.equal(await p.getByRole("log").count(), 0);
  }
  console.log("Server room: two guests continued after host close, then lost access on expiry");
}

try {
  service.listen(0, "127.0.0.1");
  await once(service, "listening");
  origin = "http://127.0.0.1:" + service.address().port;
  browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
  if (!process.argv.includes("--server-only")) await tab();
  await server();
  assert.equal(violations, 0);
  console.log("Browser isolation and opaque mailbox checks passed");
} catch (error) {
  // Playwright diagnostics can include an invitation or verification input.
  const line = error.stack?.match(/live-e2e\.mjs:(\d+)/u)?.[1];
  console.error("Failed at", stage, error.name, "line", line, "API operations", Object.fromEntries(apiCounts));
  process.exitCode = 1;
} finally {
  await browser?.close();
  service.close();
  service.closeAllConnections();
}
