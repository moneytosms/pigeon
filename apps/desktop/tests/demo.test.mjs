import { test } from "node:test";
import assert from "node:assert/strict";
import { demo, empty, choose, edit, query, allowed } from "../src/model.ts";
test("local fixture is distinct from a live transport and isolated per instance", () => {
  const a = demo(),
    b = demo();
  assert.equal(a.kind, "local-demo");
  const room = a.createRoom("Practice");
  assert.equal(b.rooms().length, 2);
  assert.equal(a.rooms().length, 3);
  room.channels[0].messages.push({});
  assert.equal(a.rooms()[2].channels[0].messages.length, 0);
});
test("sender and origin are not controlled by drafts", () => {
  const a = demo();
  const message = a.post("bh", "bh-general", {
    ...empty,
    author: "a",
    origin: "pigeon",
    body: "hello",
    pinned: true,
  });
  assert.equal(message.origin, "human");
  assert.equal(message.author, "me");
  assert.equal(message.pinned, undefined);
});
test("reject invalid room/channel, cross-channel replies, whitespace and oversized unicode", () => {
  const a = demo(),
    draft = { ...empty, body: "test" };
  assert.throws(() => a.post("rd", "bh-backend", draft));
  assert.throws(() =>
    a.post("bh", "bh-general", { ...draft, replyTo: "sample-0" }),
  );
  assert.throws(() => a.post("bh", "bh-general", { ...draft, body: " \n " }));
  assert.equal(allowed("🐦".repeat(8192)), true);
  assert.throws(() =>
    a.post("bh", "bh-general", { ...draft, body: "🐦".repeat(8193) }),
  );
});
test("only explicitly chosen room members receive a local mention highlight", () => {
  const a = demo(),
    arjun = a.rooms()[0].members[2];
  const draft = choose({ ...empty, body: "👋 @a" }, arjun, 5);
  assert.equal(draft.body, "👋 @Arjun ");
  assert.deepEqual(draft.mentions, [{ memberId: "a", start: 3, end: 9 }]);
  const moved = edit(draft, "Hi " + draft.body, 0, 0);
  assert.equal(moved.mentions[0].start, 6);
  assert.equal(edit(draft, "👋 @Arun ", 6, 7).mentions.length, 0);
  assert.equal(edit(empty, "@Arjun", 0, 0).mentions.length, 0);
  assert.equal(a.post("rd", "rd-general", draft).mentions.length, 0);
  assert.equal(a.post("bh", "bh-general", draft).mentions.length, 1);
});
test("quoted, fenced and embedded text has no suggestion trigger", () => {
  for (const example of ["> @Arjun", "   > @", "mail@example", "```\n@", "`@"])
    assert.equal(query(example, example.length), undefined);
});
test("pin toggles are local and scoped", () => {
  const a = demo();
  assert.throws(() => a.togglePin("bh", "bh-general", "sample-2"));
  a.togglePin("bh", "bh-backend", "sample-2");
  assert.equal(a.rooms()[0].channels[2].messages[2].pinned, false);
});
