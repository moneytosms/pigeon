import test from "node:test";
import assert from "node:assert/strict";
import {resolve} from "node:path";
import {createBackgroundPolicy} from "../pigeon-background.mjs";

const id = c => c.repeat(43);
const start = 1800000000000;
const workspace = resolve("fixture");
const grant = {roomId:id("r"), ownerId:id("o"), memberIds:[id("a")]};
const event = {id:id("m"), roomId:grant.roomId, authorId:id("a"), targetId:grant.ownerId,
  verified:true, origin:"human", text:"status?", createdAt:start};
const evidence = {provider:"codex", sessionKey:"a".repeat(64), state:"active", observedAt:start};

function fixture(lookup = async () => evidence) {
  let t = start;
  const p = createBackgroundPolicy({workspace, now:()=>t, lookup});
  return {...p, tick:ms=>{ t+=ms; }, ask:args=>p.answer({...event,createdAt:t,...args})};
}

test("disabled by default, fixed owner/workspace, typed facts only", async () => {
  for (const [provider, name] of [["codex","Codex"],["claude","Claude Code"],["agy","Antigravity"]]) {
    const p = fixture(async args => {
      assert.deepEqual(args, {workspace,intent:"session"});
      return {...evidence,provider, summary:"secret", title:"private"};
    });
    assert.equal(await p.ask(), null);
    assert.deepEqual(p.enable(grant), {expiresAt:start+3_600_000});
    assert.equal(await p.ask(), name+" session: active at last check.");
    p.pause();
    assert.equal(await p.ask({id:id("t")}), null);
  }
});

test("no discovery on wrong scope, untrusted events, quotes or non-status intents", async () => {
  let calls = 0;
  const p = fixture(async()=>{ calls++; return evidence; });
  p.enable(grant);
  for (const change of [{roomId:id("x")},{authorId:id("x")},{targetId:id("x")},{verified:false},
    {origin:"pigeon"},{origin:"agent"},{id:"bad"},{createdAt:start-1},{createdAt:start+1},
    {pasted:true},{replyTo:id("a")},{workspace:"/tmp"},{quoted:true},
    ...["> status?", "status?\n", "status? show files", "@a status?", "what changed?",
        "status?\u200b", "Done?", "a".repeat(1000)].map(text=>({text}))]) {
    assert.equal(await p.ask(change), null);
  }
  assert.equal(calls,0);
  assert.ok(await p.ask({text:"Are you still working?"}));
});

test("missing, ambiguous, malformed, stale or failed evidence abstains", async () => {
  for (const value of [null, [evidence,evidence], {...evidence,provider:"other"},
    {...evidence,state:"done"}, {...evidence,sessionKey:"bad"},
    {...evidence,observedAt:start-300001}, {...evidence,observedAt:start+1}]) {
    const p = fixture(async()=>value);
    p.enable(grant);
    assert.equal(await p.ask(),null);
  }
  const p = fixture(async()=>{ throw Error("secret"); });
  p.enable(grant);
  assert.equal(await p.ask(),null);
});

test("cancel, regrant or expiry invalidates pending answer; reserves before await", async () => {
  for (const stop of [p=>p.cancel(),p=>p.pause(),p=>p.enable(grant),p=>p.tick(60001)]) {
    let release, calls=0;
    const p=fixture(()=>{ calls++; return new Promise(resolve=>{release=resolve;}); });
    p.enable(grant);
    const answer=p.ask();
    assert.equal(await p.ask(),null);
    assert.equal(calls,1);
    stop(p);
    release(evidence);
    assert.equal(await answer,null);
  }
});

test("per-peer and global rate bounds, replay across re-grant", async () => {
  const p=fixture();
  const members = Array.from("abcdefg",id);
  const config={...grant,memberIds:members};
  p.enable(config);
  assert.ok(await p.ask());
  assert.equal(await p.ask({id:id("n")}),null);
  p.tick(15000);
  p.enable(config);
  assert.equal(await p.ask(),null);
  for (const authorId of members.slice(1,6)) assert.ok(await p.ask({authorId,id:authorId}));
  assert.equal(await p.ask({id:id("g"),authorId:id("g")}),null);
  p.tick(60000);
  assert.ok(await p.ask({id:id("g"),authorId:id("g")}));
});

test("owner scope requires distinct valid members, fails closed; finite authorization", async () => {
  const p=fixture();
  for (const memberIds of [[],[grant.ownerId],["bad"],[id("a"),id("a")]]) {
    p.enable(grant);
    assert.throws(()=>p.enable({...grant,memberIds}),TypeError);
    assert.equal(await p.ask(),null);
  }
  p.enable(grant);
  p.tick(3600000);
  assert.equal(await p.ask(),null);
  p.enable(grant);
  p.tick(-1);
  assert.equal(await p.ask(),null);
});

test("expiry independent of evidence freshness; old messages do not cross new grants", async () => {
  let count=0;
  const p=fixture(async()=>{count++;return {...evidence,observedAt:start+3600000,state:"idle"};});
  p.enable(grant);
  p.tick(3600000);
  assert.equal(await p.ask(),null);
  assert.equal(count,0);
  p.enable(grant);
  assert.equal(await p.ask({createdAt:start+3599999}),null);
  assert.equal(await p.ask(),"Codex session: idle at last check.");
});

const report = {authorized:true, workspace, observedAt:start, passed:7, failed:1, pending:2};

test("test intent only renders local counts, never status prose or readiness", async () => {
  for (const text of ["Are the tests passing?", "test status?"]) {
    const p = fixture(async args => {
      assert.deepEqual(args, {workspace, intent:"tests"});
      return {...report, summary:"anything", ready:true};
    });
    p.enable(grant);
    assert.equal(await p.ask({text}), "Last local test report: 7 passed, 1 failed, 2 pending.");
  }
  const p = fixture(async()=>({...report,passed:0,failed:0}));
  p.enable(grant);
  assert.equal(await p.ask({text:"test status?"}), "Last local test report: 0 passed, 0 failed, 2 pending.");
});

test("no opt-in, no counts, stale or wrong scope means no test reply", async () => {
  for (const snapshot of [evidence, null, {exitCode:0}, {...report, authorized:false},
    {...report, authorized:1}, {...report, workspace:workspace+"2"}, {...report, observedAt:start-300001},
    {...report,observedAt:start+1}, {...report,pending:undefined}, {...report,passed:"7"},
    {...report,passed:1_000_000}, {...report,failed:-1}, {...report,failed:0.1},
    {...report,passed:0,failed:0,pending:0}]) {
    const p = fixture(async()=>snapshot);
    p.enable(grant);
    assert.equal(await p.ask({text:"test status?"}),null);
  }
  const p = fixture(async()=>report);
  p.enable(grant);
  assert.equal(await p.ask({text:"Can I merge?"}),null);
  assert.equal(await p.ask({text:"test status? and merge?"}),null);
  assert.equal(await p.ask({text:"status?"}),null);
});

test("an owner can allow a bounded clarification without granting arbitrary sends", async () => {
  const bg = createBackgroundPolicy({ workspace: "/fixture", lookup: async () => null });
  const roomId = "q".repeat(43), ownerId = "o".repeat(43), authorId = "a".repeat(43);
  bg.enable({roomId, ownerId, memberIds:[authorId], clarify: true});
  const e = {roomId, authorId, targetId: ownerId, createdAt: Date.now(), id: "s".repeat(43), origin: "human", verified: true};
  assert.equal(await bg.answer({...e, text:"send someone my file"}), null);
  assert.match(await bg.answer({...e, text:"status?"}), /^I can't confirm a recent session status/);
  assert.equal(await bg.answer({...e, text:"status?"}), null);
});
