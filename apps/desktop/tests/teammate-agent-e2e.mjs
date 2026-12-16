// Chromium, production browser bundle, real encrypted relay and real local
// companion transport. Only the last provider hop is an injected fixture.
import assert from "node:assert/strict";
import { once } from "node:events";
import { execFileSync } from "node:child_process";
import { createHash, X509Certificate } from "node:crypto";
import { createServer as createHttpsServer } from "node:https";
import { request as requestHttp } from "node:http";
import { createServer } from "node:net";
import { chmod, mkdtemp, readFile, realpath, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";
import { build } from "vite";
import { createRelayServer } from "../../../scripts/relay-server.mjs";
import { startBridge } from "../../../scripts/pigeon-bridge.mjs";
import { createBackgroundPolicy } from "../../../scripts/pigeon-background.mjs";
import { createReadTools } from "../../../scripts/pigeon-read-tools.mjs";
import { recordSession, selectSession } from "../../../scripts/pigeon-session-catalog.mjs";

const dist = await mkdtemp(join(tmpdir(), "pigeon-agent-e2e-"));
const question = "Can we merge the login fix now?";
const answer = "One check is still failing. Hold the merge.";
const declined = "Can we try the empty-email case?";
const calls = [];
const networkErrors = new Set();
let browser, relay, tlsEdge, bridge, reservation, appOrigin, relayOrigin;
const originalHome = process.env.HOME;
let ownerHome;
const b = (p, name) => p.getByRole("button", { name, exact: true });
const field = (p, name) => p.getByLabel(name, { exact: true });
const choose = async (page, label, option) => {
  await field(page, label).click();
  await page.getByRole("option", { name: option, exact: true }).click();
};
const draft = p => field(p, "Message #general");

async function visit(name) {
  const page = await browser.newPage({ viewport: { width: 1050, height: 862 } });
  page.setDefaultTimeout(15000);
  page.on("pageerror", () => networkErrors.add("page error"));
  await page.context().route("**/*", route => {
    const actual = new URL(route.request().url()).origin;
    if (actual === appOrigin || actual === relayOrigin) return route.continue();
    networkErrors.add("unapproved network origin");
    return route.abort();
  });
  await page.goto(appOrigin);
  await field(page, "Display name").fill(name);
  return page;
}

async function admit(host, guest) {
  const collapsed = host.locator("details:not([open]) summary");
  if (await collapsed.first().isVisible()) await collapsed.first().click();
  await b(host, "Reveal invite").click();
  const code = await field(host, "Invite code").inputValue();
  assert.match(code, /^relay02(?:\.[\w-]{43}){4}$/);
  const hostPin = await field(host, "Your pin").inputValue();
  await b(guest, "Join a room").click();
  await field(guest, "Invite code").fill(code);
  await b(guest, "Request to join").click();
  const guestPin = await field(guest, "Your pin").inputValue();
  assert.notEqual(hostPin, guestPin);
  await field(guest, "Host pin").fill(hostPin);
  await b(guest, "Verify host").click();
  await field(host, "Guest pin").fill(guestPin);
  await b(host, "Approve guest").click();
  await draft(guest).waitFor();
  await draft(host).waitFor();
}

async function ask(p, targetName, text) {
  await choose(p, "Ask a pigeon", `@${targetName}`);
  await draft(p).fill(text);
  await b(p, "Send").click();
}

try {
  reservation = createServer();
  reservation.listen(0, "127.0.0.1");
  await once(reservation, "listening");
  const port = reservation.address().port;
  appOrigin = `http://127.0.0.1:${port}`;
  relay = createRelayServer({ appOrigin });
  relay.on("request", req => {
    if (req.method === "OPTIONS") return;
    let data = "";
    req.on("data", chunk => { if (data.length < 20000) data += chunk; });
    req.on("end", () => {
      for (const marker of [question, answer, declined, bridge.capability, "arjun-room-fixture"]) {
        if (data.includes(marker) || JSON.stringify(req.headers).includes(marker)) {
          networkErrors.add("private marker visible to relay");
        }
      }
    });
  });
  relay.listen(0, "127.0.0.1");
  await once(relay, "listening");
  const backendHost = `127.0.0.1:${relay.address().port}`;
  relayOrigin = `http://${backendHost}`;
  let pin;
  if (process.env.PIGEON_TEST_TLS === "1") {
    const scratch = await mkdtemp(join(tmpdir(), "pigeon-test-cert-"));
    try {
      execFileSync("openssl", [
        "req", "-new", "-x509", "-nodes", "-newkey", "rsa:2048", "-days", "1",
        "-subj", "/CN=127.0.0.1", "-addext", "subjectAltName=IP:127.0.0.1",
        "-keyout", join(scratch, "key.pem"), "-out", join(scratch, "cert.pem"),
      ], { stdio: "ignore" });
      const [key, cert] = await Promise.all(["key.pem", "cert.pem"].map(path => readFile(join(scratch, path))));
      pin = createHash("sha256").update(
        new X509Certificate(cert).publicKey.export({ type: "spki", format: "der" }),
      ).digest("base64");
      const relayOriginBackend = `http://${backendHost}`;
      tlsEdge = createHttpsServer({ key, cert }, (req, res) => {
        const upstream = requestHttp(relayOriginBackend, {
          method: req.method,
          path: req.url,
          headers: { ...req.headers, host: backendHost },
        }, incoming => {
          res.writeHead(incoming.statusCode, incoming.headers);
          incoming.pipe(res);
        });
        upstream.on("error", () => res.writeHead(502).end());
        req.pipe(upstream);
      });
      tlsEdge.listen(0, "127.0.0.1");
      await once(tlsEdge, "listening");
      relayOrigin = `https://127.0.0.1:${tlsEdge.address().port}`;
    } finally {
      await rm(scratch, { recursive: true, force: true });
    }
  }
  process.env.VITE_PIGEON_RELAY_ORIGIN = relayOrigin;
  process.env.VITE_PIGEON_COMPANION = "1";
  await build({
    configFile: fileURLToPath(new URL("../vite.relay.config.mjs", import.meta.url)),
    build: { outDir: dist },
    logLevel: "warn",
  });
  await new Promise((resolve, reject) => reservation.close(error => error ? reject(error) : resolve()));
  ownerHome = await realpath(await mkdtemp(join(tmpdir(), "pigeon-test-home-")));
  await chmod(ownerHome, 0o700);
  process.env.HOME = ownerHome;
  const project = await realpath(dist);
  await recordSession({ project, provider: "codex", sessionId: "fixture-session", event: "active" });
  const background = createBackgroundPolicy({
    workspace: project, lookup: () => selectSession({ project, provider: "codex" }),
  });
  bridge = await startBridge({
    background,
    makeReadTools: () => createReadTools({ project, provider: "codex" }),
    webRoot: dist, port, executable: "/fixture/codex",
    runProvider: async ({ question: input, evidence, readTools, profile }) => {
      calls.push({ input, evidence });
      assert.deepEqual(evidence, { passed: 42, failed: 1, skipped: 0 });
      const scoped = await readTools.call("pigeon_find", {});
      assert.equal(scoped.ok, true);
      assert.equal(scoped.session.provider, "codex");
      assert.equal((await readTools.call("shell", {})).ok, false);
      assert.deepEqual(profile, {model: "arjun-room-fixture", effort: "medium", summary: "none", verbosity: "high"});
      return { text: answer, provider: "codex" };
    },
  });
  assert.equal(bridge.origin, appOrigin);
  browser = await chromium.launch({
    executablePath: process.env.CHROMIUM,
    // Trust only the generated disposable test key, never bypass all TLS errors.
    args: pin ? ["--ignore-certificate-errors-spki-list=" + pin] : [],
  });
  const host = await visit("Nidhi"), arjun = await visit("Arjun"), maya = await visit("Maya");
  await b(host, "Create a room").click();
  await admit(host, arjun);
  await admit(host, maya);
  await arjun.getByText("Your pigeon in this room", { exact: true }).click();
  await field(arjun, "Codex model").fill("arjun-room-fixture");
  await choose(arjun, "Reasoning effort", "medium");
  await choose(arjun, "Reasoning summary", "none");
  await choose(arjun, "Reply detail", "high");
  await b(arjun, "Apply room settings").click();
  await arjun.getByText("Saved for this room.", { exact: true }).waitFor();
  await arjun.getByText("Your pigeon in this room", { exact: true }).click();

  // A literal @mention in ordinary text cannot cause agent activity.
  await draft(host).fill("@Arjun literal text only");
  await b(host, "Send").click();
  await arjun.getByRole("log").getByText("@Arjun literal text only", { exact: true }).waitFor();
  assert.equal(await b(arjun, "Prepare draft").count(), 0);
  assert.equal(calls.length, 0);

  await ask(host, "Arjun", declined);
  await b(arjun, "Decline request").click();
  assert.equal(calls.length, 0);
  await draft(host).pressSequentially("@Arj");
  const found = host.getByRole("listbox", { name: "Teammates" });
  await found.getByRole("option", { name: /@Arjun/ }).first().waitFor();
  await draft(host).press("Enter");
  assert.equal((await field(host, "Ask a pigeon").textContent()).trim(), "@Arjun");
  await draft(host).pressSequentially(question);
  await draft(host).press("Enter");
  await b(arjun, "Prepare draft").waitFor();
  assert.equal(await b(maya, "Prepare draft").count(), 0);
  assert.equal(calls.length, 0);
  await field(arjun, "Activation code").fill(bridge.capability);
  await arjun.getByRole("checkbox", { name: "Include my test counts for this question" }).check();
  await arjun.getByRole("checkbox", { name: "Allow this draft to read scoped session status" }).check();
  assert(await b(arjun, "Prepare draft").isDisabled());
  for (const [label, value] of Object.entries({ passed: "42", failed: "1", skipped: "0" }))
    await field(arjun, label).fill(value);
  await b(arjun, "Prepare draft").click();
  await b(arjun, "Send reply").waitFor();
  assert.equal(calls.length, 1);
  assert.equal(calls[0].input, question);
  assert.equal(await host.getByText(answer, { exact: true }).count(), 0);
  assert.equal(await maya.getByText(answer, { exact: true }).count(), 0);

  await b(arjun, "Send reply").click();
  const hostRow = host.getByRole("log").locator("article").filter({ hasText: answer });
  const mayaRow = maya.getByRole("log").locator("article").filter({ hasText: answer });
  await Promise.all([hostRow.waitFor(), mayaRow.waitFor()]);
  assert.match(await hostRow.textContent(), /Arjun\s*·\s*pigeon/i);
  assert.match(await mayaRow.textContent(), /Arjun\s*·\s*pigeon/i);
  assert.equal(await hostRow.count(), 1);
  assert.equal(calls.length, 1);
  assert.equal(await b(host, "Prepare draft").count(), 0);
  assert.equal(await b(maya, "Prepare draft").count(), 0);
  await arjun.getByText("Background session status", { exact: true }).click();
  await arjun.getByRole("checkbox", { name: /Nidhi/ }).check();
  await field(arjun, "Background activation code").fill(bridge.capability);
  await b(arjun, "Enable background status").click();
  await b(arjun, "Pause background status").waitFor();
  await ask(host, "Arjun", "status?");
  const activeAnswer = host.getByRole("log").locator("article").filter({
    hasText: "Codex session: active at last check.",
  });
  await activeAnswer.waitFor();
  assert.match(await activeAnswer.textContent(), /Arjun\s*·\s*pigeon/i);
  assert.equal(await activeAnswer.count(), 1);
  assert.equal(calls.length, 1, "background status never calls the provider");
  await b(arjun, "Pause background status").click();
  await arjun.getByText("Background session status", { exact: true }).click();
  await b(arjun, "Enable background status").waitFor();
  await b(host, "End room").click();
  await b(host, "End room for everyone").click();
  await b(arjun, "Start over").waitFor({ timeout: 40000 });
  await b(maya, "Start over").waitFor({ timeout: 40000 });
  assert.deepEqual([...networkErrors], []);
  console.log(`Three-browser teammate mention, consent, private per-room draft settings, scoped background status, labeled reply and room closure passed with fixture provider via ${pin ? "test HTTPS relay" : "loopback HTTP relay"}.`);
} finally {
  await browser?.close();
  if (reservation?.listening) reservation.close();
  if (tlsEdge) { tlsEdge.close(); tlsEdge.closeAllConnections(); }
  if (relay) {
    relay.close();
    relay.closeAllConnections();
  }
  await bridge?.close();
  if (originalHome === undefined) delete process.env.HOME;
  else process.env.HOME = originalHome;
  if (ownerHome) await rm(ownerHome, { recursive: true, force: true });
  await rm(dist, { recursive: true, force: true });
}
