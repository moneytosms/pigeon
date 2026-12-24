import assert from "node:assert/strict";
import { test } from "node:test";
import {
  ago,
  doing,
  errorText,
  finishedCount,
  hiddenFinished,
  labelRequest,
  layout,
  liveLine,
  sections,
  stateLabel,
} from "../src/watch-model.ts";

const base = {
  provider: "claude",
  session: "s",
  parent: null,
  sub: null,
  folder: "/w/sva",
  place: "w/sva",
  branch: "main",
  why: null,
  tool: null,
  detail: null,
  first_at: 1,
  last_at: 100,
  state_at: 1,
  tools: 0,
  failures: 0,
  quiet: false,
  looping: false,
  fresh: "live",
  needs_you: false,
  steps: [],
  sprite: "owl",
  color: "teal",
  task: null,
  named: false,
};
const agent = (key, extra) => ({ ...base, key, name: key, ...extra });

function view(agents) {
  return {
    agents,
    folders: [
      { folder: "/w/sva", place: "w/sva", agents: agents.map((a) => a.key) },
    ],
    timeline: [],
    counts: {},
    needs_you: agents.filter((a) => a.needs_you).length,
    sprites: [],
    colors: [],
    now: 200,
  };
}

test("needs-you comes first and subagents follow their parent", () => {
  const v = view([
    agent("a", { state: "working", tool: "Edit", detail: "x.rs" }),
    agent("b", {
      state: "waiting",
      needs_you: true,
      why: "Permission to use Bash",
    }),
    agent("a/1", { state: "working", parent: "a", sub: "Explore" }),
    agent("c", { state: "idle" }),
    agent("d", { state: "done" }),
  ]);
  const s = sections(v, false);
  assert.deepEqual(
    s.map((x) => [x.title, x.agents.map((a) => a.key)]),
    [
      ["Needs you", ["b"]],
      ["Working", ["a", "a/1"]],
      ["Your turn", ["c"]],
    ],
  );
  assert.equal(hiddenFinished(v), 1);
  assert.equal(sections(v, true).at(-1).title, "Finished");
  // A parent whose subagent needs the owner moves up with it.
  v.agents[2] = { ...v.agents[2], state: "waiting", needs_you: true };
  const first = sections(v, false)[0].agents.map((a) => a.key);
  assert.deepEqual([...first].sort(), ["a", "a/1", "b"]);
  assert.equal(first.indexOf("a/1"), first.indexOf("a") + 1);
});

test("plain lines for each state", () => {
  assert.equal(
    doing(agent("a", { state: "working", tool: "Edit", detail: "x.rs" })),
    "Edit · x.rs",
  );
  assert.equal(
    doing(agent("a", { state: "waiting" })),
    "Waiting for your answer",
  );
  assert.equal(
    doing(agent("a", { state: "working", looping: true, tool: "Bash" })),
    "Repeating the same Bash call",
  );
  assert.equal(
    doing(agent("a", { state: "idle" })),
    "Ready for your next message",
  );
  assert.equal(
    stateLabel(agent("a", { state: "working", quiet: true })),
    "Quiet",
  );
  assert.equal(
    stateLabel(agent("a", { state: "working", quiet: true, needs_you: true })),
    "Needs you",
    "the chip agrees with the needs-you summary",
  );
  assert.equal(ago(200, 100), "1m");
  assert.equal(ago(200, 250), "now");
});

test("live line reports current work and age", () => {
  assert.equal(
    liveLine(
      agent("a", {
        state: "working",
        tool: "Edit",
        detail: "board.rs",
        last_at: 196,
      }),
      200,
    ),
    "Edit · board.rs · just now",
  );
  assert.equal(
    liveLine(
      agent("a", { state: "waiting", needs_you: true, why: "permission" }),
      200,
    ),
    "Waiting for you · permission",
  );
  assert.equal(
    liveLine(agent("a", { state: "idle", last_at: 20 }), 200),
    "Your turn · 3m ago",
  );
});

test("label requests carry only allowed values", () => {
  assert.deepEqual(
    labelRequest("claude:s", {
      name: " Docs bot ",
      task: "",
      sprite: "owl",
      color: "teal",
    }),
    {
      op: "watch_label",
      key: "claude:s",
      scope: "agent",
      name: "Docs bot",
      task: "",
      sprite: "owl",
      color: "teal",
    },
  );
  assert.equal(
    labelRequest(
      "/w",
      { name: "Crew", task: "", sprite: "", color: "" },
      "folder",
    ).scope,
    "folder",
  );
  assert.throws(() =>
    labelRequest("k", {
      name: "x".repeat(41),
      task: "",
      sprite: "",
      color: "",
    }),
  );
  assert.throws(() =>
    labelRequest("k", { name: "", task: "", sprite: "dragon", color: "" }),
  );
  assert.throws(() =>
    labelRequest("k", { name: "", task: "", sprite: "", color: "red" }),
  );
  assert.equal(
    errorText(new Error("unknown_agent")),
    "That agent is no longer in the watch list.",
  );
});

test("graph puts folders, agents and subagents in columns with active edges", () => {
  const v = view([
    agent("a", { state: "working" }),
    agent("a/1", { state: "working", parent: "a" }),
    agent("a/1/x", { state: "idle", parent: "a/1" }),
    agent("d", { state: "done" }),
  ]);
  const g = layout(v, false);
  const x = Object.fromEntries(g.nodes.map((n) => [n.id, n.x]));
  assert.ok(
    x["folder:/w/sva"] < x.a && x.a < x["a/1"] && x["a/1"] < x["a/1/x"],
  );
  assert.equal(x.d, undefined);
  assert.deepEqual(
    g.edges.map((e) => [e.from, e.to, e.active]),
    [
      ["folder:/w/sva", "a", true],
      ["a", "a/1", true],
      ["a/1", "a/1/x", false],
    ],
  );
  assert.ok(g.width > x["a/1/x"]);
  assert.equal(layout(v, true).nodes.length, 5);
  assert.equal(layout(view([]), false).nodes.length, 0);
});

test("graph height includes the full final agent card", () => {
  const g = layout(view([agent("a", { state: "working" })]), false);
  const node = g.nodes.find((n) => n.kind === "agent");
  assert.ok(node);
  assert.ok(g.height >= node.y + 64 / 2 + 24);
});

test("graph columns do not overlap for one through twenty agents and helpers", () => {
  for (let count = 1; count <= 20; count++) {
    const agents = Array.from({ length: count }, (_, i) =>
      agent(`a${i}`, { folder: "/w/project", state: "working" }),
    );
    agents.push(
      ...Array.from({ length: count }, (_, i) =>
        agent(`a0/helper${i}`, {
          folder: "/w/project",
          parent: "a0",
          state: "working",
        }),
      ),
    );
    const graph = layout(view(agents), true);
    const columns = new Map();
    for (const node of graph.nodes.filter((item) => item.kind === "agent")) {
      const column = columns.get(node.x) ?? [];
      column.push(node.y);
      columns.set(node.x, column);
    }
    for (const ys of columns.values()) {
      ys.sort((a, b) => a - b);
      for (let i = 1; i < ys.length; i++)
        assert.ok(ys[i] - ys[i - 1] >= 86 + 16);
    }
  }
});

test("finished header, toggle and list use the same row count", () => {
  const v = view([
    agent("done", { state: "done" }),
    agent("done/child", { state: "done", parent: "done" }),
    agent("failed", { state: "failed" }),
    agent("active", { state: "working" }),
  ]);
  const count = finishedCount(v);
  const finishedRows = sections(v, true).find(
    (section) => section.title === "Finished",
  ).agents;
  assert.equal(count, 3);
  assert.equal(count, finishedRows.length);
});

test("spend shows estimated cost and tokens, or tokens alone without a price", async () => {
  const { spend, totalSpend } = await import("../src/watch-model.ts");
  assert.equal(spend(undefined), "");
  assert.equal(spend({ cost: 0, tokens: 0, output: 0, calls: 0, unpriced: 0 }), "");
  assert.equal(
    spend({ cost: 1.234, tokens: 3_100_000, output: 10, calls: 4, unpriced: 0 }),
    "$1.23 · 3.10M tokens",
  );
  // Some tokens came from a model without a price: the cost is a floor.
  assert.equal(
    spend({ cost: 0.5, tokens: 2000, output: 10, calls: 2, unpriced: 500 }),
    "$0.50+ · 2.00K tokens",
  );
  assert.equal(spend({ cost: 0, tokens: 1500, output: 10, calls: 1, unpriced: 1500 }), "1.50K tokens");
  assert.equal(
    totalSpend({ agents: [{ usage: { cost: 1 } }, {}, { usage: { cost: 0.25 } }] }),
    1.25,
  );
});

test("pinned agents come first, and the list groups by folder or tag", async () => {
  const { grouped, matches, parseTags } = await import("../src/watch-model.ts");
  const v = view([
    agent("a", { state: "working", tags: ["release", "docs"] }),
    agent("a/1", { state: "working", parent: "a", tags: ["release", "docs"] }),
    agent("b", { state: "done", pinned: true, own_pinned: true }),
    agent("c", { state: "idle", folder: "/w/web", place: "w/web" }),
    agent("d", { state: "done" }),
  ]);
  const titles = (s) => s.map((x) => [x.title, x.agents.map((a) => a.key)]);
  // A pinned agent shows even when finished agents are hidden.
  assert.deepEqual(titles(grouped(v, false, "state"))[0], ["Pinned", ["b"]]);
  assert.deepEqual(titles(grouped(v, false, "tag")), [
    ["Pinned", ["b"]],
    ["#docs", ["a", "a/1"]],
    ["#release", ["a", "a/1"]],
    ["No tag", ["c"]],
  ]);
  assert.deepEqual(titles(grouped(v, true, "folder")), [
    ["Pinned", ["b"]],
    ["w/web", ["c"]],
    ["w/sva", ["a", "a/1", "d"]],
  ].sort((x, y) => (x[0] === "Pinned" ? -1 : y[0] === "Pinned" ? 1 : x[0].localeCompare(y[0]))));
  assert.ok(matches(v.agents[0], "#release"));
  assert.ok(!matches(v.agents[0], "#rel"));
  assert.ok(matches(v.agents[0], "docs"));
  assert.ok(!matches(v.agents[3], "#release"));
  assert.deepEqual(parseTags(" #release, docs  Release "), ["release", "docs"]);
  assert.deepEqual(parseTags(""), []);
  assert.throws(() => parseTags("a b c d e f g"));
  assert.throws(() => parseTags("x".repeat(25)));
});

test("label requests send tags only when the form has them", async () => {
  const { labelRequest } = await import("../src/watch-model.ts");
  const form = { name: "", task: "", sprite: "", color: "" };
  assert.equal("tags" in labelRequest("k", form), false);
  assert.deepEqual(labelRequest("k", { ...form, tags: "a, #b" }).tags, ["a", "b"]);
  assert.deepEqual(labelRequest("k", { ...form, tags: "" }).tags, []);
});

test("control requests are bounded and paused agents read as paused", async () => {
  const { controlRequest, doing, stateLabel, errorText } = await import("../src/watch-model.ts");
  assert.deepEqual(controlRequest("claude:s", "pause"), { op: "watch_control", key: "claude:s", action: "pause" });
  assert.deepEqual(controlRequest("claude:s", "message", { text: "  use staging " }), {
    op: "watch_control", key: "claude:s", action: "message", text: "use staging",
  });
  assert.deepEqual(controlRequest("claude:s", "cancel", { id: 3 }).id, 3);
  assert.deepEqual(controlRequest("claude:s", "allow", { id: 4 }), {
    op: "watch_control", key: "claude:s", action: "allow", id: 4,
  });
  assert.throws(() => controlRequest("claude:s", "message", { text: "   " }));
  assert.throws(() => controlRequest("claude:s", "message", { text: "x".repeat(2001) }));
  const paused = agent("a", { state: "working", paused: true, tool: "Bash" });
  assert.equal(stateLabel(paused), "Paused");
  assert.equal(doing(paused), "Paused before its next tool");
  assert.equal(doing(agent("a", { state: "working", stopping: true })), "Stopping at its next step");
  // Pausing a finished agent changes nothing it shows.
  assert.equal(stateLabel(agent("a", { state: "done", paused: true })), "Done");
  assert.match(errorText(new Error("no_control")), /--control/);
});

test("review helpers count changes, classify patch lines and word feedback", async () => {
  const { changeCount, patchLines, feedbackText } = await import("../src/watch-model.ts");
  assert.equal(changeCount({ path: "a", added: 12, removed: 3, untracked: false }), "+12 −3");
  assert.equal(changeCount({ path: "a", added: null, removed: null, untracked: true }), "new");
  assert.equal(changeCount({ path: "a", added: null, removed: null, untracked: false }), "binary");
  assert.deepEqual(
    patchLines("diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1,2 @@\n one\n+two\n-three").map((l) => l.kind),
    ["meta", "meta", "meta", "hunk", "same", "add", "remove"],
  );
  assert.equal(feedbackText("a.rs", " Keep the old name "), "Review of your changes to a.rs:\nKeep the old name");
  assert.throws(() => feedbackText("a.rs", "  "));
  assert.throws(() => feedbackText("a.rs", "x".repeat(2000)));
});
