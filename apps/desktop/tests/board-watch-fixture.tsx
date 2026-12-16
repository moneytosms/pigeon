import { createRoot } from "react-dom/client";
import { useState } from "react";
import { Board } from "../src/board-view.tsx";
import { AgentWatch } from "../src/watch-view.tsx";
import "../src/style.css";
import "../src/workspace.css";
import "../src/agents.css";

const item = (key: string, title: string, state: string) => ({
  key,
  title,
  state,
  assignees: ["Alex"],
  updated_at: 1700000000,
});
const items = [
  item("one", "Fix stalled sync", "in_progress"),
  item("two", "Write guide", "open"),
];
const goal = { id: "g", name: "Release", source: "list" };
const board = {
  goals: [goal],
  lanes: [{ goal: "g", name: "Release", items }],
  progress: { overall: { total: 2, done: 0, percent: 0 }, lanes: [] },
  kanban: {
    columns: ["open", "in_progress", "done"].map((state) => ({
      state,
      title: state,
      count: items.filter((i) => i.state === state).length,
      items: items
        .filter((i) => i.state === state)
        .map((i) => ({ ...i, goal: "g", lane: "Release" })),
    })),
  },
  activity: [],
  metrics: [],
  refreshing: false,
  fetched_at: null,
  stale_after: 60,
};
const agent = (key: string, state: string, needs: boolean) => ({
  key,
  name: key,
  state,
  needs_you: needs,
  provider: "claude",
  session: key,
  parent: null,
  sub: null,
  folder: "/fictional/release",
  place: "release",
  branch: "feature/release",
  why: needs ? "Waiting for approval" : null,
  tool: null,
  detail: null,
  first_at: 1,
  last_at: 100,
  state_at: 1,
  tools: 2,
  failures: 0,
  quiet: false,
  looping: false,
  fresh: "live",
  steps: [],
  sprite: "owl",
  color: "teal",
  task: "Ship release",
  named: true,
});
const agents = [agent("Aster", "waiting", true), agent("Birch", "done", false)];
const watch = {
  agents,
  folders: [
    {
      folder: "/fictional/release",
      place: "release",
      agents: agents.map((a) => a.key),
    },
  ],
  timeline: [],
  counts: { waiting: 1, done: 1 },
  needs_you: 1,
  now: 200,
  sprites: [],
  colors: [],
};
const design = {
  enabled: false,
  provider: "claude",
  every: 60,
  every_options: [60],
  runs_per_day: 24,
  instruction: "Find stuck work",
  sends: "Board titles",
  pending: false,
  paused: null,
  next_at: null,
  spec_at: 100,
  changed: false,
  board: {
    title: "Next up",
    notes: [],
    lanes: [
      {
        name: "Needs attention",
        count: 2,
        done: 1,
        percent: 50,
        show: [],
        groups: [
          {
            name: "",
            count: 2,
            items: [items[0], item("three", "Completed task", "done")],
          },
        ],
        missing_goals: [],
        metrics: {},
      },
    ],
  },
  runs: [],
};
const api = async (req: { op: string }) =>
  req.op === "watch" ? watch : req.op === "agent_board" ? design : board;
function Fixture() {
  const [view, set] = useState("Board");
  return (
    <div className="workspace">
      <nav>
        <button onClick={() => set("Board")}>Board fixture</button>
        <button onClick={() => set("Live")}>Live fixture</button>
        <button onClick={() => set("List")}>List fixture</button>
        <button onClick={() => set("Timeline")}>Timeline fixture</button>
      </nav>
      {view === "Board" ? (
        <Board api={api as never} />
      ) : (
        <AgentWatch
          api={api as never}
          view={view as "Live" | "List" | "Timeline"}
        />
      )}
    </div>
  );
}
createRoot(document.getElementById("root")!).render(<Fixture />);
