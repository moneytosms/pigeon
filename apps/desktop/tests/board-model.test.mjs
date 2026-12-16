import assert from "node:assert/strict";
import { test } from "node:test";
import {
  addRequest,
  ago,
  errorText,
  safeLink,
  stale,
} from "../src/board-model.ts";

test("add-goal form builds only allowed requests", () => {
  assert.deepEqual(
    addRequest({
      source: "milestone",
      repo: "a/b",
      target: "Milestone 1",
      name: "",
    }),
    {
      op: "board_add",
      source: "milestone",
      repo: "a/b",
      milestone: "Milestone 1",
    },
  );
  assert.deepEqual(
    addRequest({
      source: "project",
      repo: "acme",
      target: "3",
      name: "Roadmap",
    }),
    {
      op: "board_add",
      source: "project",
      owner: "acme",
      number: "3",
      name: "Roadmap",
    },
  );
  assert.deepEqual(
    addRequest({ source: "list", repo: "", target: "", name: "Today" }),
    {
      op: "board_add",
      source: "list",
      name: "Today",
    },
  );
  assert.equal(
    typeof addRequest({ source: "repo", repo: "nope", target: "", name: "" }),
    "string",
  );
  assert.equal(
    typeof addRequest({
      source: "project",
      repo: "acme",
      target: "x",
      name: "",
    }),
    "string",
  );
  assert.equal(
    typeof addRequest({ source: "label", repo: "a/b", target: " ", name: "" }),
    "string",
  );
  assert.equal(
    typeof addRequest({ source: "list", repo: "", target: "", name: "" }),
    "string",
  );
});

test("display helpers", () => {
  assert.equal(ago(100, 130), "just now");
  assert.equal(ago(100, 100 + 7200), "2h ago");
  assert.equal(ago(null), "");
  assert.equal(
    safeLink("https://github.com/a/b/issues/1"),
    "https://github.com/a/b/issues/1",
  );
  assert.equal(safeLink("javascript:alert(1)"), undefined);
  assert.equal(safeLink("https://github.com.evil.example/x"), undefined);
  assert.match(errorText("github_signed_out"), /gh auth login/);
  assert.equal(errorText("something_new"), "This goal couldn't be read.");
  const view = {
    goals: [{ source: "list" }],
    fetched_at: null,
    stale_after: 300,
  };
  assert.equal(stale(view, 1000), false);
  assert.equal(stale({ ...view, goals: [{ source: "repo" }] }, 1000), true);
  assert.equal(
    stale({ ...view, goals: [{ source: "repo" }], fetched_at: 900 }, 1000),
    false,
  );
});

test("lane metrics: finish text and metric toggles", async () => {
  const { finishText, finishBasis, toggleMetric, heightsOf } =
    await import("../src/board-model.ts");
  const base = {
    closed_recent: 4,
    window_days: 21,
    min_closed: 10,
    remaining: 6,
    sized: false,
  };
  assert.equal(
    finishText({ ...base, status: "not_enough_history" }),
    "Not enough history yet",
  );
  assert.equal(
    finishBasis({ ...base, status: "not_enough_history" }),
    "4 closed in the last 21 days; an estimate needs 10.",
  );
  const range = {
    ...base,
    status: "range",
    closed_recent: 21,
    per_week: 7,
    earliest: Date.UTC(2027, 0, 8, 12) / 1000,
    latest: Date.UTC(2027, 0, 20, 12) / 1000,
  };
  assert.match(finishText(range), /^Jan \d+ to Jan \d+$/);
  assert.match(finishBasis(range), /An estimate, not a promise\.$/);
  assert.equal(
    toggleMetric(["percent", "finish"], "prs"),
    "percent,finish,prs",
  );
  assert.equal(toggleMetric(["finish"], "percent"), "percent,finish");
  assert.equal(toggleMetric(["finish"], "finish"), "default");
  assert.deepEqual(heightsOf([1, 2, 4]), [25, 50, 100]);
});

test("agent board: quota and run wording", async () => {
  const { quotaText, runText, scheduleText, unattendedText, agentError } =
    await import("../src/agent-board-model.ts");
  const v = {
    enabled: false,
    provider: "claude",
    every: 20,
    runs_per_day: 72,
    unattended: false,
    paused: null,
  };
  assert.match(
    quotaText(v),
    /^Asks claude up to 72 times a day \(every 20 minutes/,
  );
  assert.match(scheduleText(v), /^Schedule off/);
  assert.match(
    scheduleText({ ...v, enabled: true }),
    /wait for you to press Run now/,
  );
  assert.match(
    scheduleText({ ...v, enabled: true, unattended_on: true }),
    /until you clear claude/,
  );
  assert.match(
    scheduleText({
      ...v,
      enabled: true,
      unattended: true,
      unattended_on: true,
    }),
    /go without you/,
  );
  assert.match(
    unattendedText(v),
    /up to 72 times a day without waiting for you/,
  );
  assert.equal(
    scheduleText({ ...v, paused: "failed_3_times" }),
    "Turned off after 3 failed runs in a row.",
  );
  assert.equal(
    runText({ at: 1, trigger: "timer", outcome: "unchanged", repeat: 2 }),
    "Timed run: nothing changed (3 times)",
  );
  assert.match(
    runText({
      at: 1,
      trigger: "owner",
      outcome: "failed:invalid_spec",
      repeat: 0,
    }),
    /wasn.t usable/,
  );
  assert.equal(
    agentError("confirm_quota"),
    "Check the run count, then turn it on again.",
  );
});

test("team board text says exactly what is shared", async () => {
  const { shareText, goalLine, ageText, toggleGoal, teamError } =
    await import("../src/team-board-model.ts");
  const base = {
    room: "r",
    level: "off",
    goals: [],
    summary_mode: "never",
    summary: null,
    proposed: null,
    available: [{ id: "g1", name: "Launch" }],
    preview: { update: null, bytes: null },
  };
  assert.equal(shareText(base), "You share nothing with this room.");
  assert.equal(
    shareText({ ...base, level: "items", goals: ["g1"] }),
    "You share counts and open item titles for: Launch.",
  );
  assert.equal(
    shareText({ ...base, level: "counts", goals: ["gone"] }),
    "You share nothing with this room.",
  );
  assert.equal(
    goalLine({ name: "x", total: 4, done: 1, doing: 2, blocked: 0 }),
    "1 of 4 done, 2 in progress, 0 blocked",
  );
  assert.equal(ageText({ age_secs: 30, stale: false }), "just now");
  assert.equal(ageText({ age_secs: 7300, stale: true }), "2 h ago, stale");
  assert.deepEqual(toggleGoal(["a"], "b"), ["a", "b"]);
  assert.deepEqual(toggleGoal(["a", "b"], "a"), ["b"]);
  assert.equal(
    teamError("summaries_off"),
    "Turn summaries on for this room first.",
  );
});
