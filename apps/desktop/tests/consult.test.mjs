import test from "node:test";
import assert from "node:assert/strict";
import { SnapshotInbox, LocalBudget } from "../src/consult.ts";

const scope = () => ({
  owner: "a".repeat(32), room: "b".repeat(32), channel: "c".repeat(32),
  project: "d".repeat(32), epoch: 1, revision: 2, expiresAt: Date.now() + 60_000,
});
const data = () => ({
  scope: scope(), event: "e".repeat(32), observedAt: Date.now(),
  passed: 1, failed: 0, pending: 0,
});
const inbox = (s = data()) => new SnapshotInbox(s, new LocalBudget());

test("only fixed evidence is accepted; no transcripts, callbacks, or arbitrary fields", () => {
  for (const changes of [
    { passed: 10_001 }, { failed: -1 }, { pending: 0.5 }, { failed: 10_000 },
    { passed: "1" }, { failed: Infinity }, { pending: NaN }, { event: "" },
    { raw: "private marker" }, { tool: "request" }, { scope: { ...scope(), path: "private" } },
  ]) assert.throws(() => inbox({ ...data(), ...changes }), /Only bounded/);
  let read = false;
  const evidence = data();
  Object.defineProperty(evidence, "passed", { get() { read = true; return 1; } });
  assert.throws(() => inbox(evidence));
  assert.equal(read, false);
  assert.throws(() => SnapshotInbox.manual({ passed: 10000, failed: 1, pending: 0 }));
  assert.throws(() => SnapshotInbox.manual({ passed: 1, failed: 0, pending: 0, extra: "private" }));
});

test("immutable evidence, one human decision, and no worker mutation", async () => {
  const worker = { active: true, transcript: ["private marker"], checks: data() };
  const before = structuredClone(worker);
  const review = inbox(worker.checks);
  const view = review.view();
  assert.equal(view.answer, null);
  assert.equal(view.phase, "pending");
  assert.equal(view.source, "Recorded check counts");
  assert.equal(view.observedAt, worker.checks.observedAt);
  assert.ok(Object.isFrozen(view));
  const task = review.approve(worker.checks.scope);
  assert.equal(review.view().phase, "running");
  await review.approve(worker.checks.scope);
  await task;
  assert.equal(review.view().phase, "ready");
  assert.match(review.view().answer, /recorded checks passed/);
  assert.ok(!JSON.stringify(review.view()).includes("private marker"));
  assert.deepEqual(worker, before);
  review.revalidate(null);
  assert.equal(review.view().answer, null);
});

test("private manual observations describe recorded facts, never a live provider", async () => {
  const counts = { passed: 3, failed: 0, pending: 1 };
  const review = SnapshotInbox.manual(counts);
  counts.pending = 0;
  assert.equal(review.view().source, "Owner-entered counts");
  await review.approve();
  assert.match(review.view().answer, /Unknown/);
  assert.match(review.view().summary, /1 pending/);
});

test("authorization cannot follow a request into another scope or across a settings change", async () => {
  for (const key of Object.keys(scope())) {
    const observation = data();
    const next = { ...observation.scope };
    next[key] = typeof next[key] === "string" ? "f".repeat(32) : next[key] + 1;
    const review = inbox(observation);
    await review.approve(next);
    assert.equal(review.view().phase, "unavailable");
    assert.equal(review.view().answer, null);
    const pending = inbox(observation);
    const running = pending.approve(observation.scope);
    pending.revalidate(next);
    await running;
    assert.equal(pending.view().phase, "cancelled");
  }
  const stale = inbox();
  await stale.approve();
  assert.equal(stale.view().phase, "unavailable");
});

test("cancel, decline and real provider denial never yield a late answer", async () => {
  for (const [action, expected] of [
    ["cancel", "cancelled"], ["decline", "declined"], ["requestLive", "unavailable"],
  ]) {
    const review = new SnapshotInbox();
    const task = action === "decline" ? null : review.approve();
    review[action]();
    await task;
    await review.approve();
    assert.equal(review.view().phase, expected);
    assert.equal(review.view().answer, null);
    assert.equal(review.view().summary, "");
  }
});

test("future, stale, expired and changed clocks fail closed even during approval", async () => {
  const now = Date.now();
  for (const observedAt of [now + 60_000, now - 900_000]) {
    assert.equal(inbox({ ...data(), observedAt }).view().phase, "expired");
  }
  assert.equal(inbox({ ...data(), scope: { ...scope(), expiresAt: now } }).view().phase, "expired");
  const initial = Date.now;
  for (const delta of [-60_000, 60_001]) {
    const review = new SnapshotInbox();
    const task = review.approve();
    try {
      Date.now = () => initial() + delta;
      assert.equal(review.view().phase, "expired");
      await task;
    } finally {
      Date.now = initial;
    }
    assert.equal(review.view().answer, null);
  }
});

test("one active turn, no repeated event, no budget refund on cancellation", async () => {
  const budget = new LocalBudget();
  const trial = data();
  const first = new SnapshotInbox(trial, budget);
  const a = first.approve(trial.scope);
  const second = new SnapshotInbox({ ...trial, event: "f".repeat(32) }, budget);
  await second.approve(trial.scope);
  assert.equal(second.view().phase, "unavailable");
  first.cancel();
  await a;
  const replay = new SnapshotInbox(trial, budget);
  await replay.approve(trial.scope);
  assert.equal(replay.view().phase, "unavailable");
  for (let i = 1; i <= 30; i++) {
    const current = new SnapshotInbox({ ...trial, event: i.toString(16).padStart(32, "0") }, budget);
    const task = current.approve(trial.scope);
    assert.equal(current.view().phase, i < 30 ? "running" : "unavailable");
    current.cancel();
    await task;
  }
});
