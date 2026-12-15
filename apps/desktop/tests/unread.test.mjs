import assert from "node:assert/strict";
import { test } from "node:test";
import { badge, shouldMarkRead, title, totalUnread } from "../src/unread.ts";

test("mentions outrank plain unread counts and labels are spoken", () => {
  assert.equal(badge({}), undefined);
  assert.equal(badge({ unread: 0, mentions: 0 }), undefined);
  assert.deepEqual(badge({ unread: 3 }), {
    text: "3",
    mention: false,
    label: "3 unread messages",
  });
  assert.equal(badge({ unread: 140 })?.text, "99+");
  assert.deepEqual(badge({ unread: 3, mentions: 1 }), {
    text: "@1",
    mention: true,
    label: "1 unread mention",
  });
});

test("the window title counts unread messages across rooms", () => {
  assert.equal(totalUnread([{ unread: 2 }, {}, { unread: 5 }]), 7);
  assert.equal(title([{}]), "Pigeon");
  assert.equal(title([{ unread: 4 }]), "(4) Pigeon");
  assert.equal(title([{ unread: 400 }]), "(99+) Pigeon");
});

test("a room is marked read only when its newest message is in view", () => {
  const seen = { unread: 2, atEnd: true, visible: true, last: "m9" };
  assert.equal(shouldMarkRead(seen), true);
  assert.equal(shouldMarkRead({ ...seen, unread: 0 }), false);
  assert.equal(shouldMarkRead({ ...seen, atEnd: false }), false);
  assert.equal(shouldMarkRead({ ...seen, visible: false }), false);
  assert.equal(shouldMarkRead({ ...seen, last: undefined }), false);
  assert.equal(shouldMarkRead({ ...seen, marked: "m9" }), false);
});
