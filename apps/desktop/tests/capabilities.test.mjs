import assert from "node:assert/strict";
import { test } from "node:test";
import { detect, errorCode, NONE, PROBES, sameCapabilities, supported } from "../src/capabilities.ts";

const NO_ROOM = "0".repeat(32);

test("a refusal from the view allowlist or an older daemon means missing", () => {
  for (const code of ["invalid_request", "unavailable", "unsupported", "invalid", "name_required", "busy", ""])
    assert.equal(supported({ error: Error(code) }), false, code);
  // The desktop shell rejects with a bare string, the web view with an Error.
  assert.equal(supported({ error: "invalid_request" }), false);
  assert.equal(supported({ error: undefined }), false);
});

test("success or a handler's own refusal means the operation exists", () => {
  assert.equal(supported({ ok: true }), true);
  for (const code of ["room_unavailable", "send_refused", "invalid_room", "unknown_channel"])
    assert.equal(supported({ error: code }), true, code);
  assert.equal(errorCode(Error("not_owner")), "not_owner");
  assert.equal(errorCode({ message: "x" }), "");
});

test("probes never name a real room or carry content that could be stored", () => {
  for (const [feature, probe] of Object.entries(PROBES)) {
    assert.ok(probe.room === NO_ROOM || probe.room === "probe", feature);
    assert.notEqual(probe.room, "local", feature);
  }
  assert.equal(PROBES.replies.text, "");
  assert.deepEqual(Object.keys(PROBES).sort(), Object.keys(NONE).sort());
});

function daemon(known) {
  const seen = [];
  const api = async (request) => {
    seen.push(request);
    if (!known(request)) throw "invalid_request";
    if (request.op === "pins") return { room: request.room, channel: request.room, pins: [] };
    throw Error(request.op === "ask_clear" ? "invalid_room" : "room_unavailable");
  };
  return { api, seen };
}

test("an older daemon gets every control hidden", async () => {
  const { api, seen } = daemon(() => false);
  assert.deepEqual(await detect(api), NONE);
  assert.equal(seen.length, Object.keys(PROBES).length);
});

test("each feature is detected on its own", async () => {
  const { api } = daemon((r) => r.op === "channels" || r.op === "pins" || "expires" in r);
  assert.deepEqual(await detect(api), { ...NONE, channels: true, topics: true, inviteExpiry: true });
  const replies = daemon((r) => "reply_to" in r);
  assert.deepEqual(await detect(replies.api), { ...NONE, replies: true });
  const all = daemon(() => true);
  assert.deepEqual(await detect(all.api), {
    channels: true, topics: true, replies: true, lifetime: true, inviteExpiry: true, roomPause: true,
  });
});

test("topics need channels; pins alone do not show channel controls", async () => {
  const { api } = daemon((r) => r.op === "pins");
  assert.deepEqual(await detect(api), NONE);
});

test("capability sets compare by value", () => {
  assert.equal(sameCapabilities(NONE, { ...NONE }), true);
  assert.equal(sameCapabilities(NONE, { ...NONE, replies: true }), false);
});
