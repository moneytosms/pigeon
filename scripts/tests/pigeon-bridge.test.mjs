import { test } from "node:test";
import assert from "node:assert/strict";
import { request } from "node:http";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { mkdtemp, mkdir, writeFile, symlink, rm } from "node:fs/promises";
import { startBridge } from "../pigeon-bridge.mjs";

const approved = { question: "What failed?", approved: true };
const executable = process.execPath;
const runProvider = async () => ({ provider: "codex", text: "Review me" });

async function makeRoot(t) {
  const root = await mkdtemp(join(tmpdir(), "pigeon-bridge-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  await writeFile(
    join(root, "index.html"),
    '<script src="./assets/app.js"></script>',
  );
  await writeFile(join(root, "private.txt"), "not for the web");
  return root;
}

async function fixture(t, options = {}) {
  const webRoot = await makeRoot(t);
  await mkdir(join(webRoot, "assets"));
  await writeFile(join(webRoot, "assets/app.js"), "ok");
  const bridge = await startBridge({
    webRoot,
    executable,
    runProvider,
    ...options,
  });
  t.after(bridge.close);
  const { origin, capability } = bridge;
  assert.match(origin, /^http:\/\/127\.0\.0\.1:\d+$/);
  assert.match(capability, /^[\w-]{43}$/);
  return ({
    method = "POST",
    path = "/api/pigeon/draft",
    data = approved,
    headers = {},
    signal,
  } = {}) => {
    const body = method === "POST" ? JSON.stringify(data) : "";
    const merged = {
      origin,
      "x-pigeon-capability": capability,
      "content-type": "application/json",
      "content-length": Buffer.byteLength(body),
      ...headers,
    };
    return new Promise((ok, fail) => {
      const req = request(
        origin,
        { method, path, headers: merged, signal },
        (res) => {
          let text = "";
          res.on("data", (chunk) => (text += chunk));
          res.on("end", () => {
            assert.equal(res.headers["access-control-allow-origin"], undefined);
            assert.ok(!text.includes(capability));
            ok([res.statusCode, text]);
          });
        },
      );
      req.on("error", fail);
      req.end(body);
    });
  };
}

test("only exact same-origin activated calls and explicit approvals reach the provider", async (t) => {
  const seen = [];
  const send = await fixture(t, {
    runProvider: async (input) => {
      seen.push(input);
      return runProvider();
    },
  });
  for (const headers of [
    { origin: "null" },
    { origin: "" },
    { origin: "https://example.com" },
    { host: "localhost" },
    { "sec-fetch-site": "cross-site" },
    { "x-pigeon-capability": "" },
    { "x-pigeon-capability": "x".repeat(43) },
  ]) {
    assert.equal((await send({ headers }))[0], 403);
  }
  assert.equal((await send({ method: "OPTIONS" }))[0], 404);
  for (const data of [
    null,
    {},
    { question: "ok" },
    { ...approved, approved: false },
    { ...approved, command: "no" },
    { ...approved, question: "🤔".repeat(251) },
    { ...approved, question: "x".repeat(9000) },
    { ...approved, question: "\0" },
    { ...approved, evidence: { passed: 2, failed: 1, skipped: 0 } },
    {
      ...approved,
      evidenceApproved: true,
      evidence: { passed: -1, failed: 0, skipped: 1 },
    },
  ]) {
    assert.equal((await send({ data }))[0], 400);
  }
  assert.equal(seen.length, 0);
  assert.deepEqual(await send(), [200, '{"draft":"Review me"}']);
  assert.equal(seen[0].evidence, undefined);
  const evidence = { passed: 2, failed: 1, skipped: 0 };
  await send({ data: { ...approved, evidence, evidenceApproved: true } });
  assert.deepEqual(seen[1].evidence, evidence);
  assert.equal(seen[1].question, approved.question);
});

test("only exact static assets in the startup snapshot are served", async (t) => {
  const send = await fixture(t);
  assert.deepEqual(await send({ method: "GET", path: "/assets/app.js" }), [
    200,
    "ok",
  ]);
  for (const path of [
    "/private.txt",
    "/assets/../private.txt",
    "//index.html",
    "/%",
    "/index.html?x",
    "/assets/%2e%2e/private.txt",
    "/api/pigeon/draft",
    "/assets/%00",
    "/assets\\app.js",
  ]) {
    assert.equal((await send({ method: "GET", path }))[0], 404);
  }
});

test(
  "symlink directory forbidden",
  { skip: process.platform === "win32" },
  async (t) => {
    const webRoot = await makeRoot(t);
    await writeFile(join(webRoot, "app.js"), "injected");
    await symlink(webRoot, join(webRoot, "assets"));
    await assert.rejects(
      startBridge({ webRoot, executable, runProvider }),
      /Unsafe/,
    );
  },
);

test("provider failure is never reflected into the page", async (t) => {
  const send = await fixture(t, {
    runProvider: async () => {
      throw Error("private provider details");
    },
  });
  const [status, body] = await send();
  assert.equal(status, 502);
  assert.ok(!body.includes("private provider details"));
});

test("timer cancels worker even when it never responds", async (t) => {
  let worker;
  const send = await fixture(t, {
    timeoutMs: 30,
    runProvider: ({ signal }) => {
      worker = signal;
      return new Promise(() => {});
    },
  });
  assert.equal((await send())[0], 504);
  assert.ok(worker.aborted);
});

test(
  "disconnect cancels the worker and concurrent attempts cannot start another",
  { timeout: 5000 },
  async (t) => {
    const started = Promise.withResolvers(),
      stopped = Promise.withResolvers();
    const send = await fixture(t, {
      runProvider: ({ signal }) => {
        signal.addEventListener("abort", () => stopped.resolve());
        started.resolve();
        return new Promise(() => {});
      },
    });
    const controller = new AbortController();
    const call = assert.rejects(send({ signal: controller.signal }), {
      name: "AbortError",
    });
    await started.promise;
    assert.equal((await send())[0], 409);
    controller.abort();
    await call;
    await stopped.promise;
  },
);

test("background status needs local approval, a matching room, and one fresh addressed request", async t => {
  const { createBackgroundPolicy } = await import("../pigeon-background.mjs");
  const roomId = "r".repeat(43), ownerId = "o".repeat(43), authorId = "a".repeat(43);
  let reads = 0;
  const background = createBackgroundPolicy({
    workspace: "/fixture",
    lookup: async () => {
      ++reads;
      return { provider: "agy", sessionKey: "c".repeat(64), state: "active", observedAt: Date.now() };
    },
  });
  const send = await fixture(t, { background, presenceOnly: true });
  const arm = "/api/pigeon/arm", poll = "/api/pigeon/background";
  const grant = { roomId, ownerId, memberIds: [authorId], approved: true };
  const event = { roomId, authorId, targetId: ownerId, id: "e".repeat(43), origin: "human",
    createdAt: Date.now(), text: "status?" };
  assert.equal((await send())[0], 404);
  assert.equal((await send({ path: arm, data: { ...grant, approved: false } }))[0], 400);
  assert.deepEqual(await send({ path: poll, data: event }), [200, '{"text":null}']);
  assert.equal((await send({ path: arm, data: grant, headers: { origin: "https://bad.example" } }))[0], 403);
  assert.equal((await send({ path: arm, data: grant }))[0], 200);
  event.createdAt = Date.now();
  for (const data of [{ ...event, roomId: "b".repeat(43) }, { ...event, origin: "pigeon" },
    { ...event, text: "run tests" }, { ...event, authorId: "p".repeat(43) }]) {
    assert.deepEqual(await send({ path: poll, data }), [200, '{"text":null}']);
  }
  assert.equal(reads, 0);
  assert.deepEqual(await send({ path: poll, data: event }), [200, '{"text":"Antigravity session: active at last check."}']);
  assert.deepEqual(await send({ path: poll, data: event }), [200, '{"text":null}']);
  assert.equal(reads, 1);
  assert.equal((await send({ path: "/api/pigeon/disarm", data: {} }))[0], 200);
  assert.deepEqual(await send({ path: poll, data: { ...event, id: "f".repeat(43) } }), [200, '{"text":null}']);
});

test("room profiles apply to one approved draft and cannot change process arguments", async t => {
  const captured = [];
  const defaults = { model: "companion-model", effort: "medium", verbosity: "low" };
  const send = await fixture(t, { profile: defaults, runProvider: async input => {
    captured.push(input.profile);
    return runProvider();
  } });
  for (const roomProfile of [null, [], { args: ["--dangerously-bypass-approvals-and-sandbox"] },
    { sandbox: "unrestricted" }, { model: "--help" }, { summary: "unlimited" },
    { verbosity: "extreme" }, JSON.parse('{"__proto__":{"exec":"forbidden"}}')]) {
    assert.equal((await send({ data: { ...approved, roomProfile } }))[0], 400);
  }
  assert.equal(captured.length, 0);
  assert.equal((await send({ data: { ...approved, roomProfile: {
    model: "first-room-model", effort: "high", summary: "none",
  } } }))[0], 200);
  assert.equal((await send({ data: { ...approved, roomProfile: {
    model: "second-room-model", verbosity: "high",
  } } }))[0], 200);
  assert.equal((await send())[0], 200);
  assert.deepEqual(captured, [
    { model: "first-room-model", effort: "high", verbosity: "low", summary: "none" },
    { model: "second-room-model", verbosity: "high" },
    { model: "companion-model", effort: "medium", verbosity: "low" },
  ]);
});
