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
