import assert from "node:assert/strict";
import { test } from "node:test";
import {
  latestMention,
  mentionAlert,
  mentionRooms,
  requestAlerts,
  presenceNotifications,
  agentAlerts,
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

const agent = (key, needs, extra = {}) => ({
  key,
  name: "Hazel Egret",
  needs_you: needs,
  state: needs ? "waiting" : "working",
  state_at: 10,
  why: needs ? "Claude needs your permission to use Bash" : null,
  tool: "Bash",
  detail: null,
  sub: null,
  quiet: false,
  looping: false,
  place: "Projects/sva",
  ...extra,
});
const hidden = { visible: false, agents: false };

test("an agent that starts to need you alerts once, never on first load", () => {
  assert.deepEqual(agentAlerts(undefined, [agent("a", true)], on, hidden), []);
  const alerts = agentAlerts([agent("a", false)], [agent("a", true)], on, hidden);
  assert.equal(alerts.length, 1);
  assert.equal(alerts[0].agent, "a");
  assert.equal(alerts[0].title, "Hazel Egret needs you in Projects/sva");
  // Without previews the reason stays in Pigeon.
  assert.equal(alerts[0].body, "Open Agents to see why.");
  // Still waiting on the next poll: no second alert.
  assert.deepEqual(agentAlerts([agent("a", true)], [agent("a", true)], on, hidden), []);
  // Unless it asks something new: a prompt can follow another between polls.
  const asks = (id) => agent("a", true, { asks: [{ id, at: 1, tool: "Bash", text: "ls", cut: false }] });
  assert.deepEqual(agentAlerts([asks(1)], [asks(1)], on, hidden), []);
  assert.equal(agentAlerts([asks(1)], [asks(2)], on, hidden).length, 1);
  // A new agent that already needs you alerts.
  assert.equal(agentAlerts([], [agent("b", true)], on, hidden).length, 1);
  // An agent that stopped needing you is quiet.
  assert.deepEqual(agentAlerts([agent("a", true)], [agent("a", false)], on, hidden), []);
});

test("agent alerts respect settings, the open Agents page and previews", () => {
  const before = [agent("a", false)];
  const after = [agent("a", true)];
  assert.deepEqual(agentAlerts(before, after, { ...on, agents: false }, hidden), []);
  assert.deepEqual(agentAlerts(before, after, { ...on, enabled: false }, hidden), []);
  assert.deepEqual(agentAlerts(before, after, presenceNotifications(on, "dnd"), hidden), []);
  assert.deepEqual(agentAlerts(before, after, on, { visible: true, agents: true }), []);
  // Looking at a room still alerts about an agent.
  assert.equal(agentAlerts(before, after, on, { visible: true, agents: false }).length, 1);
  const shown = agentAlerts(before, after, { ...on, preview: true }, hidden);
  assert.equal(shown[0].body, "Claude needs your permission to use Bash");
  const loop = agentAlerts(before, [agent("a", true, { state: "working", why: null, looping: true })], { ...on, preview: true }, hidden);
  assert.equal(loop[0].body, "Repeating the same Bash call");
  // A different wait on the same agent gets its own key.
  const later = agentAlerts([agent("a", false)], [agent("a", true, { state_at: 99 })], on, hidden);
  assert.notEqual(later[0].key, alerts0Key());
});
function alerts0Key() {
  return agentAlerts([agent("a", false)], [agent("a", true)], on, hidden)[0].key;
}
