import assert from "node:assert/strict";
import { test } from "node:test";
import { defaultRoomName, inviteIn, looksLikeInvite } from "../src/invite-text.ts";

const PAGE = "https://moneytosms.github.io/pigeon/guest/#";
const code = "eyJyb29tIjoiNWNmNTMyNWFlYzZjMzliOWUxNmRjM2I0NzI0MTU3ZTIiLCJob3N0Ijoi";
const link = PAGE + code;

test("invites are found as people paste them", () => {
  for (const text of [
    link,
    `  ${link}\n`,
    `<${link}>`,
    `Join here: ${link}.`,
    `"${link}"`,
    `${PAGE}${code.slice(0, 30)}\n${code.slice(30)}`,
    code,
    `#${code}`,
  ]) {
    assert.equal(inviteIn(text), link, JSON.stringify(text));
    assert.ok(looksLikeInvite(text));
  }
});

test("other pages and plain text are not invites", () => {
  for (const text of [
    link.replace("moneytosms", "untrusted"),
    `https://example.org/#${code}`,
    "hello there",
    "",
  ]) {
    assert.equal(inviteIn(text), "", JSON.stringify(text));
  }
});

test("new rooms are named after their owner when it fits", () => {
  assert.equal(defaultRoomName("Mira"), "Mira's room");
  assert.equal(defaultRoomName(" "), "");
  assert.equal(defaultRoomName("x".repeat(40)), "");
});
