// Optional Node 24 real loopback test. The transport below only supplies the
// browser's absolute URL + Origin, never a key or an approval.
import test from "node:test";
import assert from "node:assert/strict";
import { setTimeout as delay } from "node:timers/promises";
import { createLiveServer } from "../../../scripts/live-server.mjs";
import { startHosted } from "../src/hosted.ts";
import { seal, open, randomKey, from64, to64 } from "../src/room-api.ts";

test("random nonces and authenticated room, direction and body", async () => {
  const key = randomKey(), aad = "room1-a-to-b", text = "same body 🎉";
  const box = await seal(key, aad, text);
  assert.notEqual(box, await seal(key, aad, text));
  assert.equal(await open(key, aad, box), text);
  await assert.rejects(open(key, "room2-a-to-b", box));
  await assert.rejects(open(key, "room1-b-to-a", box));
  await assert.rejects(open(randomKey(), aad, box));
  const bytes = from64(box);
  bytes[12] ^= 1;
  await assert.rejects(open(key, aad, to64(bytes)));
});

test("two approved guests can converse after owner departure; relay cannot replay", {timeout:30000}, async t => {
  const server = createLiveServer();
  await new Promise((resolve,reject) => server.once("error",reject).listen(0,"127.0.0.1",resolve));
  const origin = "http://127.0.0.1:" + server.address().port;
  const sessions = [];
  const realFetch = globalThis.fetch;
  globalThis.location = { origin };
  t.after(async () => {
    await Promise.allSettled(sessions.map(s => s.close()));
    globalThis.fetch = realFetch;
    delete globalThis.location;
    await new Promise(resolve => { server.close(resolve); server.closeAllConnections(); });
  });
  const wire = [];
  let replay = false, replayed = false;
  globalThis.fetch = async (path, opts) => {
    assert.match(path,/^\/api\/[a-z]+$/);
    assert.equal(opts.credentials, "omit");
    assert.equal(opts.redirect, "error");
    wire.push(opts.body);
    const response = await realFetch(origin + path, {...opts, headers: {...opts.headers, origin}});
    if (replay && path === "/api/poll" && response.ok) {
      const p = await response.clone().json();
      if (p.messages.length) {
        const last = p.messages.at(-1);
        p.messages.push({...last, seq:last.seq+1});
        replayed = true;
        replay = false;
        return Response.json(p);
      }
    }
    return response;
  };
  async function enter(code) {
    const view = {};
    const session = await startHosted(code ? "guest" : "host", code || "", s => Object.assign(view,s));
    sessions.push(session);
    return {view,session};
  }
  const wait = async condition => {
    for(let i=0; i<140; i++) {
      if(condition()) return;
      await delay(50);
    }
    assert.fail("Timed out waiting for a verified room transition");
  };
  const host = await enter();
  const first = host.view.code;
  const denied = await enter(first);
  await wait(() => host.view.phase === "verify");
  assert.throws(() => host.session.verify("0".repeat(64)));
  await host.session.deny();
  await wait(() => denied.view.phase === "blocked");
  await assert.rejects(enter(first));
  async function approve() {
    const guest = await enter(host.view.code);
    await wait(() => host.view.phase === "verify");
    assert.throws(() => guest.session.verify("0".repeat(64)));
    guest.session.verify(host.view.pin);
    host.session.verify(guest.view.pin);
    await wait(() => guest.view.phase === "open" && host.view.phase === "open");
    return guest;
  }
  const a = await approve(), b = await approve();
  await wait(() => [a,b,host].every(p => p.view.count === 3));
  await host.session.close();
  await wait(() => [a,b].every(p => p.view.count === 2));
  const text = "synthetic secret\n\nReady 👩🏽‍💻";
  await assert.rejects(a.session.send("hidden\u202econtrol"));
  replay = true;
  await a.session.send(text);
  await wait(() => b.view.messages.length > 0);
  assert(replayed);
  assert.deepEqual(b.view.messages.map(m=>m.body), [text]);
  await b.session.send("reply after departure");
  await wait(() => a.view.messages.length === 2);
  assert.equal(a.view.messages[1].body,"reply after departure");
  for(const marker of [first.split(".").at(-1), "synthetic secret", "reply after departure"]) {
    assert(!wire.some(body => body.includes(marker)));
  }
});
