import assert from "node:assert/strict";
import { test } from "node:test";
import {
  channelError, cleanChannelName, contextRows, currentChannel, groupChannels, moveTarget,
  pinned, validCategory, validChannelName, validNote,
} from "../src/channels.ts";

const ROOM = "a".repeat(32);
const ch = (id, name, extra = {}) => ({ id, name, category: null, archived: false, ...extra });
const list = [
  ch(ROOM, "general", { general: true }),
  ch("b1", "frontend", { category: "Build" }),
  ch("r1", "random"),
  ch("b2", "backend", { category: "Build" }),
  ch("old", "launch", { archived: true, category: "Build" }),
  ch("o1", "ops", { category: "Run" }),
];

test("open channels group by category in host order; archived ones are separate", () => {
  const { groups, archived } = groupChannels(list);
  assert.deepEqual(
    groups.map((g) => [g.category, g.channels.map((c) => c.name)]),
    [["", ["general", "random"]], ["Build", ["frontend", "backend"]], ["Run", ["ops"]]],
  );
  assert.deepEqual(archived.map((c) => c.name), ["launch"]);
  assert.deepEqual(groupChannels([]).groups, []);
});

test("up and down swap with the neighbour in the same visible group", () => {
  // backend (index 3) up lands where frontend (position 2) is.
  assert.equal(moveTarget(list, "b2", -1), 2);
  // frontend down lands where backend (position 4) is, skipping random.
  assert.equal(moveTarget(list, "b1", 1), 4);
  assert.equal(moveTarget(list, "r1", -1), 1);
  assert.equal(moveTarget(list, ROOM, -1), undefined);
  assert.equal(moveTarget(list, "b2", 1), undefined, "the archived channel is not a neighbour");
  assert.equal(moveTarget(list, "o1", 1), undefined);
  assert.equal(moveTarget(list, "old", -1), undefined, "archived channels do not move");
  assert.equal(moveTarget(list, "missing", 1), undefined);
});

test("the shown channel falls back to #general for this room only", () => {
  const rooms = { room: ROOM, owner: true, version: 3, channels: list };
  assert.equal(currentChannel(rooms, "b1", ROOM).name, "frontend");
  assert.equal(currentChannel(rooms, "gone", ROOM).name, "general");
  assert.equal(currentChannel(rooms, "", ROOM).name, "general");
  assert.equal(currentChannel(rooms, "b1", "other"), undefined, "a stale list from another room");
  assert.equal(currentChannel(undefined, "b1", ROOM), undefined);
});

test("names, categories and notes follow the daemon's limits", () => {
  assert.equal(cleanChannelName("  ##frontend "), "frontend");
  for (const good of ["frontend", "ops-2", "Ünïcode", "x".repeat(32)]) assert.equal(validChannelName(good), true, good);
  for (const bad of ["", "two words", "#x", "x".repeat(33), "f".repeat(32), "A".repeat(32).replace(/A/g, "b"), "tab\tname", "rtl" + String.fromCharCode(0x202e) + "abc"])
    assert.equal(validChannelName(bad), false, bad);
  assert.equal(validCategory(""), true);
  assert.equal(validCategory("Build"), true);
  assert.equal(validCategory(" Build"), false);
  assert.equal(validCategory("c".repeat(41)), false);
  assert.equal(validNote(""), true, "empty clears a field");
  assert.equal(validNote("Ship the beta by Friday"), true);
  assert.equal(validNote("two\nlines"), false);
  assert.equal(validNote(" padded"), false);
  assert.equal(validNote("é".repeat(101)), false, "200 bytes, not characters");
  assert.equal(validNote("<b>bold</b>"), true, "markup is just text");
});

test("context rows keep only filled fields, in a fixed order", () => {
  assert.deepEqual(
    contextRows({ owners: "Ada", purpose: "Checkout", repository: null, workstream: "" }),
    [{ key: "purpose", label: "Purpose", value: "Checkout" }, { key: "owners", label: "Owners", value: "Ada" }],
  );
  assert.deepEqual(contextRows(undefined), []);
});

test("pins and errors", () => {
  assert.equal(pinned({ ...list[0], pins: ["m1"] }, "m1"), true);
  assert.equal(pinned({ ...list[0], pins: null }, "m1"), false);
  assert.equal(pinned(undefined, "m1"), false);
  assert.match(channelError("channel_exists"), /already exists/);
  assert.match(channelError("whatever"), /Couldn’t change/);
});
