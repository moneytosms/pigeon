// Real browser cryptography and HTTP loopback relay. Only Origin (normally
// supplied by the browser) and the explicitly named failure cases are modeled.
import test from "node:test";
import assert from "node:assert/strict";
import { setTimeout as wait } from "node:timers/promises";
import { createRelayServer } from "../../../scripts/relay-server.mjs";
import { startRelay } from "../src/hosted.ts";

async function until(f) {
  for (let i = 0; i < 180; i++) {
    if (f()) return;
    await wait(50);
  }
  assert.fail("Room transition timed out");
}

async function fixture(t, humanOnly = false) {
  const appOrigin = "http://127.0.0.1:4321";
  const server = createRelayServer({ appOrigin });
  await new Promise((resolve, reject) => server.once("error", reject).listen(0, "127.0.0.1", resolve));
  const relay = "http://127.0.0.1:" + server.address().port;
  const sessions = [];
  const fetch = globalThis.fetch;
  const cursor = { hook: null, wire: [] };
  globalThis.location = { origin: appOrigin };
  globalThis.fetch = async (url, opts) => {
    assert.equal(new URL(url).origin, relay);
    assert.equal(opts.credentials, "omit");
    assert.equal(opts.referrerPolicy, "no-referrer");
    assert.equal(opts.redirect, "error");
    assert.equal(opts.mode, "cors");
    cursor.wire.push(opts.body);
    const send = () => fetch(url, { ...opts, headers: { ...opts.headers, origin: appOrigin } });
    return cursor.hook ? cursor.hook(url.split("/").at(-1), opts, send) : send();
  };
  t.after(async () => {
    cursor.hook = null;
    await Promise.allSettled(sessions.map(s => s.close()));
    globalThis.fetch = fetch;
    delete globalThis.location;
    await new Promise(resolve => { server.close(resolve); server.closeAllConnections(); });
  });
  async function enter(code = "", displayName) {
    const view = {};
    const session = await startRelay(code ? "guest" : "host", code, s => Object.assign(view, s), relay, displayName, !code && humanOnly);
    sessions.push(session);
    return { view, session };
  }
  const host = await enter();
  async function approve(name) {
    const guest = await enter(host.view.code, name);
    await until(() => host.view.phase === "verify");
    assert.equal(host.view.code, "");
    guest.session.verify(host.view.pin);
    host.session.verify(guest.view.pin);
    await until(() => guest.view.phase === "open" && host.view.phase === "open");
    return guest;
  }
  return { host, approve, cursor, enter };
}

test("host re-encrypts for other guests; malformed input only retires its own route", { timeout: 35_000 }, async t => {
  const { host, approve, cursor } = await fixture(t);
  const first = host.view.code;
  let sender;
  cursor.hook = async (op, opts, send) => {
    const response = await send();
    if (op === "join") sender = "Bearer " + (await response.clone().json()).token;
    return response;
  };
  const a = await approve();
  cursor.hook = null;
  assert.ok(sender);
  assert.notEqual(host.view.code.split(".").at(-1), first.split(".").at(-1));
  const b = await approve();
  const body = "Over the bridge 👋\nAlmost there";
  await a.session.send(body);
  await until(() => b.view.messages[0]?.body === body);
  assert.equal(host.view.messages[0].body, body);
  assert.equal(a.view.messages[0].delivered, false);
  assert(!cursor.wire.some(text => text.includes(first.split(".").at(-1)) || text.includes("Over the bridge")));
  cursor.hook = async (op, opts, send) => {
    if (op === "send" && opts.headers.Authorization === sender) {
      const packet = JSON.parse(opts.body);
      packet.box = (packet.box[0] === "Q" ? "R" : "Q") + packet.box.slice(1);
      opts.body = JSON.stringify(packet);
      cursor.hook = null;
    }
    return send();
  };
  await a.session.send("Corrupt me").catch(() => {});
  await until(() => host.view.count === 2 && a.view.phase === "blocked");
  await b.session.send("Still here");
  await until(() => host.view.messages.at(-1).body === "Still here");
  assert.equal(host.view.messages.length, 2);
  await b.session.close();
  await assert.rejects(host.session.send("Nobody home"));
  await until(() => host.view.phase === "waiting");
  assert.ok(host.view.code);
});

test("a stale relay roster and repeated old host packets cannot renew a guest lease", { timeout: 35_000 }, async t => {
  const { host, approve, cursor } = await fixture(t);
  let oldResponse;
  cursor.hook = async (op, opts, send) => {
    const res = await send();
    if (op === "poll" && res.ok) {
      const p = await res.clone().json();
      if (p.messages.some(m => m.from === p.owner)) oldResponse = p;
    }
    return res;
  };
  const a = await approve();
  assert.ok(oldResponse);
  await host.session.close();
  let seq = oldResponse.messages.at(-1).seq;
  cursor.hook = async (op, opts, send) => {
    if (op === "poll") {
      const messages = oldResponse.messages.map(m => ({ ...m, seq: ++seq }));
      return Response.json({ ...oldResponse, messages });
    }
    if (op === "send") return Response.json({ seq: ++seq });
    return send();
  };
  const now = Date.now;
  try {
    Date.now = () => now() + 10_000;
    await wait(1_500);
    assert.equal(a.view.phase, "open");
    assert.ok(seq > oldResponse.messages.at(-1).seq);
    Date.now = () => now() + 21_000;
    await assert.rejects(a.session.send("Expired"));
    await until(() => a.view.phase === "closed" || a.view.phase === "blocked");
    assert.deepEqual(a.view.messages, []);
  } finally {
    Date.now = now;
  }
});

test("an active browser pair keeps its keys and can chat after 30 minutes", {timeout: 35_000}, async t => {
  // Only drive relay poll timers; fetch, crypto and watchdog still run normally.
  const realTimeout = globalThis.setTimeout;
  const realNow = Date.now;
  let elapsed = 0;
  const pending = [];
  Date.now = () => realNow() + elapsed;
  globalThis.setTimeout = (callback, ms, ...args) => {
    if (ms !== 650) return realTimeout(callback, ms, ...args);
    pending.push(callback);
    return undefined;
  };
  try {
    const {host, enter} = await fixture(t);
    const guest = await enter(host.view.code);
    async function pollBoth() {
      assert.equal(pending.length,2);
      for (const poll of pending.splice(0)) poll();
      for (let i=0; i<2000 && pending.length < 2; i++) await wait(1);
      assert.equal(pending.length,2);
    }
    await pollBoth();
    guest.session.verify(host.view.pin);
    host.session.verify(guest.view.pin);
    await until(()=>host.view.code !== "");
    for (let i=0; i<5; i++) await pollBoth();
    assert.equal(guest.view.phase,"open");
    const firstInvite = host.view.code;
    for (let i=0; i<460; i++) {
      elapsed += 4_000;
      await pollBoth();
    }
    assert.notEqual(host.view.code,firstInvite);
    assert.equal(host.view.expires,null);
    assert.equal(guest.view.expires,null);
    await guest.session.send("Still here");
    await pollBoth();
    assert.equal(host.view.messages.at(-1)?.body,"Still here");
    await host.session.close();
    await assert.rejects(guest.session.send("Room closed"));
  } finally {
    globalThis.setTimeout = realTimeout;
    Date.now = realNow;
  }
});

test("an explicit tag reaches the selected key, with one attributed response and no feedback loop", { timeout: 25_000 }, async t => {
  const { host, approve, cursor, enter } = await fixture(t);
  await assert.rejects(enter(host.view.code.replace("relay02", "relay01")));
  await assert.rejects(enter(host.view.code, "spoof\u202e"));
  const a = await approve("Arjun");
  const b = await approve("Arjun");
  await until(() => a.view.members.length === 3);
  assert.notEqual(a.view.selfId, b.view.selfId);
  assert.equal(a.view.members.filter(m => m.name === "Arjun").length, 2);
  await a.session.send("@Arjun just pasted");
  await until(() => b.view.messages.length === 1);
  assert.equal(b.view.messages[0].targetId, undefined);
  await assert.rejects(a.session.send("bad", { targetId: a.view.selfId }));
  await assert.rejects(a.session.send("bad", { targetId: "unknown" }));
  await a.session.send("Ready to integrate?", { targetId: b.view.selfId });
  await until(() => b.view.messages.length === 2);
  const question = b.view.messages.at(-1);
  assert.equal(question.targetId, b.view.selfId);
  assert.equal(question.authorId, a.view.selfId);
  assert.equal(question.id, a.view.messages.at(-1).id);
  assert.equal(question.origin, "human");
  const response = { origin: "pigeon", replyTo: question.id };
  await assert.rejects(host.session.send("impersonation", response));
  await assert.rejects(b.session.send("bot loop", { ...response, targetId: a.view.selfId }));
  await b.session.send("Waiting on tests.", response);
  await until(() => a.view.messages.length === 3);
  const reply = a.view.messages.at(-1);
  assert.equal(reply.origin, "pigeon");
  assert.equal(reply.authorId, b.view.selfId);
  assert.equal(reply.replyTo, question.id);
  assert.equal(reply.targetId, undefined);
  await assert.rejects(b.session.send("duplicate", response));
  await assert.rejects(a.session.send("loop", { origin: "pigeon", replyTo: reply.id }));
  assert(!cursor.wire.some(text => /Arjun|Ready to integrate|Waiting on tests/.test(text)));
  await b.session.close();
  await until(() => a.view.members.length === 2);
  await assert.rejects(a.session.send("stale tag", { targetId: question.targetId }));
  await host.session.send("Still here", { targetId: a.view.selfId });
  await until(() => a.view.messages.length === 4);
  assert.equal(a.view.messages.at(-1).authorId, host.view.selfId);
});

test("people-only policy survives invite rotation and cannot be flipped by editing the invite", { timeout: 30_000 }, async t => {
  const { host, approve, enter } = await fixture(t, true);
  assert.match(host.view.code, /^human02\./);
  const guest = await approve("Arjun");
  assert.equal(guest.view.humanOnly, true);
  assert.equal(host.view.humanOnly, true);
  assert.match(host.view.code, /^human02\./);
  for (const [sender, other] of [[guest, host], [host, guest]]) {
    await assert.rejects(sender.session.send("Status?", { targetId: other.view.selfId }));
    await assert.rejects(sender.session.send("Done", { origin: "pigeon", replyTo: other.view.selfId }));
  }
  await guest.session.send("@Host just text");
  await until(() => host.view.messages.length === 1);
  assert.equal(host.view.messages[0].sender, "Arjun");
  assert.equal(host.view.messages[0].targetId, undefined);
  const mismatch = await enter(host.view.code.replace("human02", "relay02"), "Wrong mode");
  await until(() => host.view.phase === "verify");
  mismatch.session.verify(host.view.pin);
  host.session.verify(mismatch.view.pin);
  await until(() => mismatch.view.phase === "blocked");
  assert.deepEqual(mismatch.view.members, []);
  assert.equal(mismatch.view.selfId, undefined);
  await until(() => host.view.phase === "open");
  await host.session.send("Still here");
  await until(() => guest.view.messages.length === 2);
  assert.equal(guest.view.messages.at(-1).body, "Still here");
});
