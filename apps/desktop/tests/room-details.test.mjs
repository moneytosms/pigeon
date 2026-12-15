import assert from "node:assert/strict";
import { test } from "node:test";
import { fingerprint, inviteFacts, knownRoomName } from "../src/fingerprint.ts";
import { END_PRESETS, endLine, endPreset, INVITE_DEFAULT, INVITE_PRESETS, invitePreset, timeLeft } from "../src/lifetime.ts";
import { canReply, replyChip, replyParent, snippet } from "../src/reply.ts";

const HOST = "0123456789abcdef".repeat(4);
const ROOM = "c".repeat(32);
const link = (value) =>
  "https://moneytosms.github.io/pigeon/guest/#" +
  Buffer.from(JSON.stringify(value)).toString("base64url");

test("a host fingerprint is the first 16 hex characters in groups of four", () => {
  assert.equal(fingerprint(HOST), "0123 4567 89AB CDEF");
  assert.equal(fingerprint(HOST, 8), "0123 4567");
  for (const bad of [undefined, "", "xyz", HOST.slice(1), HOST.toUpperCase(), HOST + "0"])
    assert.equal(fingerprint(bad), "", String(bad));
});

test("invite links state their room, host and deadline, and nothing else is trusted", () => {
  const invite = { room: ROOM, host: HOST, nonce: "d".repeat(64), relay: 0 };
  assert.deepEqual(inviteFacts(link(invite)), { room: ROOM, host: HOST });
  assert.deepEqual(inviteFacts("  " + link({ ...invite, expires: 1900000000 }) + "\n"), {
    room: ROOM, host: HOST, expires: 1900000000,
  });
  for (const bad of [
    "", "not a link", "https://example.invalid/#!!!", link([invite]), link({ ...invite, host: "short" }),
    link({ ...invite, room: "../etc" }), link({ ...invite, expires: "soon" }), link({ ...invite, expires: -1 }),
    link({ ...invite, pad: "x".repeat(800) }),
  ])
    assert.equal(inviteFacts(bad), undefined, bad.slice(0, 60));
});

test("a joining room shows its name only once the host shared it", () => {
  assert.equal(knownRoomName("Joining…"), undefined);
  assert.equal(knownRoomName(""), undefined);
  assert.equal(knownRoomName("Sprint 12"), "Sprint 12");
});

test("end-time presets are exactly the daemon's", () => {
  assert.deepEqual(END_PRESETS.map((p) => p.value), ["none", "24h", "48h", "7d"]);
  assert.deepEqual(END_PRESETS.map((p) => p.seconds), [0, 86400, 172800, 604800]);
  assert.equal(endPreset("48h"), "48h");
  assert.equal(endPreset("1y"), "none");
});

test("invite lifetimes stay inside 5 minutes to 7 days and default to 24 hours", () => {
  assert.equal(INVITE_DEFAULT, 86400);
  for (const p of INVITE_PRESETS) assert.ok(p.seconds >= 300 && p.seconds <= 604800, p.label);
  assert.ok(INVITE_PRESETS.some((p) => p.seconds === INVITE_DEFAULT));
  assert.equal(invitePreset(3600), 3600);
  assert.equal(invitePreset(999), INVITE_DEFAULT);
});

test("time left reads naturally and the room end line handles no end", () => {
  const now = 1_800_000_000;
  assert.equal(timeLeft(now + 30, now), "in 1 minute");
  assert.equal(timeLeft(now + 45 * 60, now), "in 45 minutes");
  assert.equal(timeLeft(now + 3600, now), "in 1 hour");
  assert.equal(timeLeft(now + 47 * 3600, now), "in 47 hours");
  assert.equal(timeLeft(now + 7 * 86400, now), "in 7 days");
  assert.equal(timeLeft(now - 5, now), "now");
  assert.equal(endLine(null, now), undefined);
  assert.equal(endLine(undefined, now), undefined);
  assert.equal(endLine(now + 86400, now), "Room ends in 24 hours");
  assert.equal(endLine(now - 1, now), "Room ended");
});

const msg = (extra) => ({
  id: "e".repeat(32), room: ROOM, author: "bob", name: "Bob", text: "Hello", at: 1,
  kind: "human", mine: false, delivered: true, ...extra,
});

test("only delivered shared messages from people or pigeons take a reply", () => {
  assert.equal(canReply(msg(), ROOM), true);
  assert.equal(canReply(msg({ kind: "pigeon" }), ROOM), true);
  assert.equal(canReply(msg({ kind: "ask_status" }), ROOM), false);
  assert.equal(canReply(msg({ delivered: false }), ROOM), false);
  assert.equal(canReply(msg({ room: "local", id: "1" }), "local"), false);
  assert.equal(canReply(msg(), "other"), false);
  assert.equal(canReply(msg({ id: "short" }), ROOM), false);
});

test("the reply chip names who and shows one shortened line", () => {
  assert.deepEqual(replyChip(msg({ text: "\n  First   line \nsecond" })), {
    id: "e".repeat(32), name: "Bob", snippet: "First line",
  });
  assert.equal(replyChip(msg({ mine: true })).name, "yourself");
  assert.equal(snippet("x".repeat(100)).length, 80);
  assert.ok(snippet("x".repeat(100)).endsWith("…"));
  assert.equal(snippet("🕊".repeat(90)), "🕊".repeat(79) + "…", "never splits a character");
});

test("a reply shows what it answers, or says the parent isn't here", () => {
  const parent = msg({ id: "f".repeat(32), name: "Ada", text: "Is the build green?" });
  const child = msg({ reply_to: parent.id, text: "Yes" });
  assert.deepEqual(replyParent(child, [parent, child]), { name: "Ada", snippet: "Is the build green?" });
  assert.deepEqual(replyParent(child, [child]), { name: undefined, snippet: "an earlier message" });
  assert.equal(replyParent(msg(), [parent]), undefined);
  // Pigeon answers and receipts keep their own presentation.
  assert.equal(replyParent(msg({ kind: "pigeon", reply_to: parent.id }), [parent]), undefined);
  const receipt = msg({ id: parent.id, kind: "ask_status", text: "declined" });
  assert.deepEqual(replyParent(child, [receipt, child]).snippet, "an earlier message");
});
