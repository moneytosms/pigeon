import assert from "node:assert/strict";
import { test } from "node:test";
import {
  latestMention,
  mentionAlert,
  mentionRooms,
  requestAlerts,
  presenceNotifications,
} from "../src/notify.ts";

const on = { enabled: true, preview: false, muted: [] };
const away = { room: "other", visible: false };
test("DND and Auto silence notifications without changing preferences", () => {
  for (const mode of ["dnd", "auto"]) {
    const settings = presenceNotifications(on, mode);
    assert.deepEqual(mentionRooms([room("a")], [room("a", 1)], settings, away), []);
    assert.deepEqual(requestAlerts([], [{ request_id: "q", status: "checking", room: "a" }], [room("a")], settings, { ...away, requests: false }), []);
  }
  assert.equal(presenceNotifications(on, "available"), on);
  assert.equal(presenceNotifications(on, undefined), on);
  assert.equal(on.enabled, true);
});
const room = (id, mentions = 0) => ({
  id,
  name: "Room " + id,
  mentions,
  members: [{ id: "ada", name: "Ada" }],
});

test("a mention notifies once, never on first load, mute or while watched", () => {
  assert.deepEqual(mentionRooms(undefined, [room("a", 2)], on, away), []);
  assert.deepEqual(mentionRooms([room("a", 0)], [room("a", 1)], on, away), ["a"]);
  assert.deepEqual(mentionRooms([room("a", 1)], [room("a", 1)], on, away), []);
  assert.deepEqual(mentionRooms([room("a", 2)], [room("a", 0)], on, away), []);
  assert.deepEqual(mentionRooms([], [room("b", 1)], on, away), ["b"]);
  assert.deepEqual(
    mentionRooms([room("a")], [room("a", 1)], { ...on, muted: ["a"] }, away),
    [],
  );
  assert.deepEqual(
    mentionRooms([room("a")], [room("a", 1)], { ...on, enabled: false }, away),
    [],
  );
  assert.deepEqual(
    mentionRooms([room("a")], [room("a", 1)], on, { room: "a", visible: true }),
    [],
  );
  assert.deepEqual(
    mentionRooms([room("a")], [room("a", 1)], on, { room: "a", visible: false }),
    ["a"],
  );
});

test("previews stay off unless chosen and text is flattened", () => {
  const m = { id: "m1", name: "Ada", text: "is the\nlogin API ready?", mine: false };
  const hidden = mentionAlert(room("a"), m, on);
  assert.equal(hidden.title, "Ada mentioned you in #Room a");
  assert.equal(hidden.body, "Open Pigeon to read it.");
  assert.equal(hidden.key, "mention:a:m1");
  const shown = mentionAlert(room("a"), m, { ...on, preview: true });
  assert.equal(shown.body, "is the login API ready?");
  const long = mentionAlert(room("a"), { ...m, text: "x".repeat(500) }, {
    ...on,
    preview: true,
  });
  assert.equal(Array.from(long.body).length, 140);
});

test("only someone else's message to me counts as a mention", () => {
  const rows = [
    { id: "1", mine: false, target: "me", kind: "human" },
    { id: "2", mine: true, target: "me", kind: "human" },
    { id: "3", mine: false, target: "bo", kind: "human" },
    { id: "4", mine: false, target: "me", kind: "ask_status" },
  ];
  assert.equal(latestMention(rows, "me")?.id, "1");
  assert.equal(latestMention(rows, undefined), undefined);
});

test("requests notify when they arrive and when a draft is ready", () => {
  const ask = {
    id: "1",
    request_id: "r1",
    room: "a",
    asker: "ada",
    question: "Ready?",
    answer: null,
    at: 1,
    automatic: false,
    status: "checking",
  };
  const view = { ...away, requests: false };
  assert.deepEqual(requestAlerts(undefined, [ask], [room("a")], on, view), []);
  const arrived = requestAlerts([], [ask], [room("a")], on, view);
  assert.equal(arrived.length, 1);
  assert.equal(arrived[0].title, "Ada asked your pigeon in #Room a");
  assert.equal(arrived[0].body, "Review it in Requests.");
  assert.deepEqual(requestAlerts([ask], [ask], [room("a")], on, view), []);
  const running = { ...ask, status: "running" };
  assert.deepEqual(requestAlerts([ask], [running], [room("a")], on, view), []);
  const review = { ...ask, status: "review" };
  const ready = requestAlerts([running], [review], [room("a")], on, view);
  assert.equal(ready[0].title, "A draft for Ada is ready to review");
  assert.deepEqual(requestAlerts([], [{ ...ask, status: "sent" }], [], on, view), []);
  assert.deepEqual(
    requestAlerts([], [ask], [room("a")], { ...on, muted: ["a"] }, view),
    [],
  );
  assert.deepEqual(
    requestAlerts([], [ask], [room("a")], on, { ...view, visible: true, requests: true }),
    [],
  );
  assert.equal(
    requestAlerts([], [ask], [], { ...on, preview: true }, view)[0].body,
    "Ready?",
  );
  assert.equal(
    requestAlerts([], [ask], [], on, view)[0].title,
    "A teammate asked your pigeon",
  );
});
