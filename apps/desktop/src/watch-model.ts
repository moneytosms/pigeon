// Agent watch (owner only). Pure helpers so the view and tests agree on what
// needs attention, how agents are labelled and where they sit in the graph.
import { formatCost, formatTokens } from "./usage-model.ts";
export type WatchState = "working" | "waiting" | "idle" | "done" | "failed";
export type WatchStep = {
  at: number;
  event: string;
  tool?: string;
  detail?: string;
};
export type WatchAgent = {
  key: string;
  provider: string;
  session: string;
  parent: string | null;
  sub: string | null;
  folder: string;
  place: string;
  branch: string | null;
  state: WatchState;
  why: string | null;
  tool: string | null;
  detail: string | null;
  first_at: number;
  last_at: number;
  state_at: number;
  tools: number;
  failures: number;
  quiet: boolean;
  looping: boolean;
  fresh: "live" | "recent" | "stale";
  needs_you: boolean;
  steps: WatchStep[];
  name: string;
  sprite: string;
  color: string;
  task: string | null;
  named: boolean;
  /** Pinned here, by its parent or by its folder. Older daemons omit it. */
  pinned?: boolean;
  /** Pinned by its own label. */
  own_pinned?: boolean;
  /** Tags from its folder, its parent and itself. */
  tags?: string[];
  /** Tags set on this agent only. */
  own_tags?: string[];
  /** Its hooks run in control mode: pause, stop and messages reach it. */
  control?: boolean;
  paused?: boolean;
  stopping?: boolean;
  /** Its latest reply can be read on demand (Peek). */
  peek?: boolean;
  /** Open permission prompts that can be answered here. */
  asks?: WatchAsk[];
  /** Pigeon knows which terminal it runs in. */
  terminal?: boolean;
  /** Messages waiting for its next step. Top-level agents only. */
  notes?: WatchNote[];
  /** Local usage for this session, helpers included. Top-level agents only,
   * and only with usage turned on and a matching transcript. */
  usage?: AgentUsage;
};
export type AgentUsage = {
  cost: number;
  tokens: number;
  output: number;
  calls: number;
  /** Tokens from models without a known price. */
  unpriced: number;
};
/** `cut` means the request was too long to show whole, so it can only be denied. */
export type WatchAsk = { id: number; at: number; tool: string | null; text: string; cut: boolean };
export type WatchNote = { id: number; at: number; text: string };
export type ControlAction = "pause" | "resume" | "stop" | "message" | "cancel" | "allow" | "deny";
export const MAX_NOTE = 2000;

export type ChangedFile = {
  path: string;
  added: number | null;
  removed: number | null;
  untracked: boolean;
};
export type Changes =
  | { state: "known"; files: ChangedFile[]; withheld: number; not_listed: number }
  | { state: "unknown"; reason: string };
export type Patch =
  | { state: "known"; path: string; patch: string; cut: boolean }
  | { state: "unknown"; reason: string };

/** "+12 −3", "new", or "binary" for a file in the review list. */
export function changeCount(f: ChangedFile) {
  if (f.untracked) return "new";
  if (f.added === null || f.removed === null) return "binary";
  return `+${f.added} −${f.removed}`;
}

/** Each patch line with its kind, for plain-text rendering (never markup). */
export function patchLines(patch: string) {
  return patch.split("\n").map((text) => ({
    text,
    kind:
      text.startsWith("+++") || text.startsWith("---") || text.startsWith("diff ") || text.startsWith("index ")
        ? "meta"
        : text.startsWith("@@")
          ? "hunk"
          : text.startsWith("+")
            ? "add"
            : text.startsWith("-")
              ? "remove"
              : "same",
  }));
}

/** Review feedback as the message an agent receives. */
export function feedbackText(file: string, text: string) {
  const body = text.trim();
  if (!body) throw Error("Write your feedback first.");
  const message = `Review of your changes to ${file}:\n${body}`;
  if ([...message].length > MAX_NOTE)
    throw Error(`Use feedback of ${MAX_NOTE - 40} characters or fewer.`);
  return message;
}

/** Build a `watch_control` request for one agent. */
export function controlRequest(
  key: string,
  action: ControlAction,
  extra: { text?: string; id?: number } = {},
): { op: "watch_control"; key: string; action: ControlAction; [k: string]: string | number } {
  if (action === "message") {
    const text = (extra.text ?? "").trim();
    if (!text) throw Error("Write a message first.");
    if ([...text].length > MAX_NOTE)
      throw Error(`Use a message of ${MAX_NOTE} characters or fewer.`);
    return { op: "watch_control", key, action, text };
  }
  if (action === "cancel" || action === "allow" || action === "deny") return { op: "watch_control", key, action, id: extra.id ?? 0 };
  return { op: "watch_control", key, action };
}
export type WatchFolder = {
  folder: string;
  place: string;
  agents: string[];
  label?: { name?: string; sprite?: string; color?: string; task?: string };
};
export type WatchView = {
  agents: WatchAgent[];
  folders: WatchFolder[];
  timeline: (WatchStep & { key: string })[];
  counts: Partial<Record<WatchState, number>>;
  needs_you: number;
  sprites: string[];
  colors: string[];
  now: number;
  /** Whether local usage is on; older daemons omit it. */
  usage_on?: boolean;
};

/** "$1.24 · 3.10M tokens", or tokens alone when no price is known. */
export function spend(u: AgentUsage | undefined) {
  if (!u || (u.tokens === 0 && u.cost === 0)) return "";
  const tokens = `${formatTokens(u.tokens)} tokens`;
  if (u.cost > 0) return `${formatCost(u.cost)}${u.unpriced > 0 ? "+" : ""} · ${tokens}`;
  return tokens;
}

/** Estimated cost across top-level agents in the view. */
export function totalSpend(view: WatchView) {
  return view.agents.reduce((sum, a) => sum + (a.usage?.cost ?? 0), 0);
}

export const SPRITES = [
  "pigeon",
  "owl",
  "crow",
  "parrot",
  "robot",
  "ghost",
  "slime",
  "cat",
] as const;
export const COLORS = [
  "coral",
  "amber",
  "lime",
  "teal",
  "sky",
  "violet",
  "rose",
  "slate",
] as const;
export const MAX_NAME = 40;
export const MAX_TASK = 120;
export const MAX_TAGS = 6;
export const MAX_TAG = 24;

export function ago(now: number, at: number) {
  const s = Math.max(0, now - at);
  if (s < 60) return "now";
  if (s < 3600) return `${Math.floor(s / 60)}m`;
  if (s < 86400) return `${Math.floor(s / 3600)}h`;
  return `${Math.floor(s / 86400)}d`;
}

export function eventLabel(event: string, tool?: string) {
  const labels: Record<string, string> = {
    start: "Started",
    prompt: "New request",
    waiting: "Waiting for you",
    sub_start: "Started a helper",
    sub_stop: "Helper finished",
    end: "Finished",
    done: "Finished",
    idle: "Your turn",
    stop: "Stopped",
  };
  if (event === "tool") return `${tool ? "Ran" : "Used"} ${tool ?? "a tool"}`;
  if (event === "waiting" && tool) return `Waiting to run ${tool}`;
  const raw = event.replaceAll("_", " ");
  return labels[event] ?? raw.charAt(0).toUpperCase() + raw.slice(1);
}

/** One plain line on what the agent is doing or waiting for. */
export function doing(a: WatchAgent) {
  if (a.stopping) return "Stopping at its next step";
  if (a.paused && a.state === "working") return "Paused before its next tool";
  if (a.state === "waiting") return a.why ?? "Waiting for your answer";
  if (a.state === "failed") return a.why ?? "Stopped with an error";
  if (a.looping) return `Repeating the same ${a.tool ?? "tool"} call`;
  if (a.quiet) return "No report for 10 minutes";
  if (a.state === "working") {
    if (!a.tool) return a.sub ? `Working as ${a.sub}` : "Working";
    return a.detail ? `${a.tool} · ${a.detail}` : a.tool;
  }
  if (a.state === "idle") return a.why ?? "Ready for your next message";
  // Done: the chip already says so.
  return "";
}

/** "5m ago", or "just now" when under a minute. */
export function since(now: number, at: number) {
  const a = ago(now, at);
  return a === "now" ? "just now" : `${a} ago`;
}

export function liveLine(a: WatchAgent, now: number) {
  if (a.needs_you) return `Waiting for you · ${a.why ?? "response"}`;
  if (a.state === "working")
    return `${a.tool ?? "Working"}${a.detail ? ` · ${a.detail}` : ""} · ${since(now, a.last_at)}`;
  if (a.state === "idle") return `Your turn · ${since(now, a.last_at)}`;
  // The chip next to this line already names the state.
  return since(now, a.last_at);
}

export function stateLabel(a: WatchAgent) {
  if (a.paused && (a.state === "working" || a.state === "waiting")) return "Paused";
  if (a.needs_you || a.state === "waiting") return "Needs you";
  if (a.state === "failed") return "Failed";
  if (a.looping) return "Looping?";
  if (a.quiet) return "Quiet";
  if (a.state === "working") return "Working";
  if (a.state === "idle") return "Your turn";
  return "Done";
}

export type Section = { title: string; agents: WatchAgent[] };

/** Needs-you first, then working, your turn and finished. Subagents follow
 * their parent inside the same section as the parent. */
export function sections(view: WatchView, finished: boolean): Section[] {
  const roots = view.agents.filter(
    (a) => !a.parent || !view.agents.some((p) => p.key === a.parent),
  );
  const children = (key: string) => view.agents.filter((a) => a.parent === key);
  const groups: [string, (a: WatchAgent) => boolean][] = [
    ["Pinned", (a) => !!a.pinned],
    [
      "Needs you",
      (a) => a.needs_you || children(a.key).some((c) => c.needs_you),
    ],
    ["Working", (a) => a.state === "working"],
    ["Your turn", (a) => a.state === "idle"],
    ["Finished", () => true],
  ];
  const seen = new Set<string>();
  const out: Section[] = [];
  for (const [title, test] of groups) {
    if (title === "Finished" && !finished) continue;
    const list: WatchAgent[] = [];
    for (const a of roots) {
      if (seen.has(a.key) || !test(a)) continue;
      seen.add(a.key);
      list.push(a, ...children(a.key));
    }
    if (list.length) out.push({ title, agents: list });
  }
  return out;
}

export type GroupBy = "state" | "folder" | "tag";

/** The list grouped by state (the default), folder or tag. Pinned agents come
 * first in every grouping; an agent with two tags shows under both. */
export function grouped(
  view: WatchView,
  finished: boolean,
  by: GroupBy,
): Section[] {
  if (by === "state") return sections(view, finished);
  const roots = view.agents.filter(
    (a) => !a.parent || !view.agents.some((p) => p.key === a.parent),
  );
  const children = (key: string) => view.agents.filter((a) => a.parent === key);
  const shown = (a: WatchAgent) =>
    finished || a.needs_you || (a.state !== "done" && a.state !== "failed");
  const out: Section[] = [];
  const pinned = roots.filter((a) => a.pinned);
  if (pinned.length)
    out.push({
      title: "Pinned",
      agents: pinned.flatMap((a) => [a, ...children(a.key)]),
    });
  const rest = roots.filter((a) => !a.pinned && shown(a));
  const buckets = new Map<string, WatchAgent[]>();
  const put = (title: string, a: WatchAgent) => {
    const list = buckets.get(title) ?? [];
    list.push(a, ...children(a.key));
    buckets.set(title, list);
  };
  for (const a of rest) {
    if (by === "folder") {
      const f = view.folders.find((x) => x.folder === a.folder);
      put(f?.label?.name ?? (a.place || "Unknown folder"), a);
    } else if (a.tags?.length) {
      for (const t of a.tags) put(`#${t}`, a);
    } else put("No tag", a);
  }
  const titles = [...buckets.keys()].sort((x, y) =>
    x === "No tag" ? 1 : y === "No tag" ? -1 : x.localeCompare(y),
  );
  for (const title of titles) out.push({ title, agents: buckets.get(title)! });
  return out;
}

/** Search by name, task, folder, state or tag. `#tag` matches that tag only. */
export function matches(a: WatchAgent, query: string) {
  const q = query.trim().toLowerCase();
  if (!q) return true;
  if (q.startsWith("#") && q.length > 1)
    return (a.tags ?? []).some((t) => t.toLowerCase() === q.slice(1));
  return [a.name, a.task, a.place, a.folder, stateLabel(a), ...(a.tags ?? [])].some(
    (v) => v?.toLowerCase().includes(q),
  );
}

/** Tags typed as "release, docs #ui": split, trimmed, unique, bounded. */
export function parseTags(text: string) {
  const out: string[] = [];
  for (const raw of text.split(/[,\s]+/)) {
    const t = raw.replace(/^#+/, "").trim();
    if (!t) continue;
    if ([...t].length > MAX_TAG)
      throw Error(`Use tags of ${MAX_TAG} characters or fewer.`);
    if (!out.some((o) => o.toLowerCase() === t.toLowerCase())) out.push(t);
  }
  if (out.length > MAX_TAGS) throw Error(`Use ${MAX_TAGS} tags or fewer.`);
  return out;
}

export function finishedCount(view: WatchView) {
  const roots = view.agents.filter(
    (a) => !a.parent || !view.agents.some((p) => p.key === a.parent),
  );
  return roots
    .filter((a) => (a.state === "done" || a.state === "failed") && !a.needs_you)
    .reduce(
      (count, a) =>
        count +
        1 +
        view.agents.filter((child) => child.parent === a.key).length,
      0,
    );
}

export function hiddenFinished(view: WatchView) {
  return finishedCount(view);
}

export type LabelForm = {
  name: string;
  task: string;
  sprite: string;
  color: string;
  /** Comma or space separated; left out of the request when undefined. */
  tags?: string;
};

/** Build a `watch_label` request; only the view's allowed keys and values. */
export function labelRequest(
  key: string,
  form: LabelForm,
  scope: "agent" | "folder" = "agent",
) {
  const name = form.name.trim();
  const task = form.task.trim();
  if ([...name].length > MAX_NAME)
    throw Error("Use a name of 40 characters or fewer.");
  if ([...task].length > MAX_TASK)
    throw Error("Use a task of 120 characters or fewer.");
  if (form.sprite && !(SPRITES as readonly string[]).includes(form.sprite))
    throw Error("Pick one of the sprites shown.");
  if (form.color && !(COLORS as readonly string[]).includes(form.color))
    throw Error("Pick one of the colors shown.");
  const req: { op: "watch_label"; [field: string]: string | string[] } = {
    op: "watch_label",
    key,
    scope,
    name,
    task,
    sprite: form.sprite,
    color: form.color,
  };
  if (form.tags !== undefined) req.tags = parseTags(form.tags);
  return req;
}

export type GraphNode = {
  id: string;
  kind: "folder" | "agent";
  x: number;
  y: number;
  agent?: WatchAgent;
  label: string;
};
export type GraphEdge = { from: string; to: string; active: boolean };
export type Graph = {
  nodes: GraphNode[];
  edges: GraphEdge[];
  width: number;
  height: number;
};

export const ROW = 64;
export const NODE_HEIGHT = ROW + 22;
export const NODE_GAP = 16;
export const NODE_PITCH = NODE_HEIGHT + NODE_GAP;
const COLUMNS = [20, 250, 500];

/** Folders on the left, their agents in the middle, subagents on the right.
 * A deeper chain keeps stepping right. */
export function layout(view: WatchView, finished: boolean): Graph {
  const shown = view.agents.filter(
    (a) =>
      finished || a.needs_you || (a.state !== "done" && a.state !== "failed"),
  );
  const byKey = new Map(shown.map((a) => [a.key, a]));
  const kids = (key: string) => shown.filter((a) => a.parent === key);
  const nodes: GraphNode[] = [];
  const edges: GraphEdge[] = [];
  let row = 0;
  let depthMax = 1;
  const folders = [...new Set(shown.map((a) => a.folder))].sort();
  for (const folder of folders) {
    const roots = shown.filter(
      (a) => a.folder === folder && (!a.parent || !byKey.has(a.parent)),
    );
    if (!roots.length) continue;
    const start = row;
    const place = (a: WatchAgent, depth: number) => {
      depthMax = Math.max(depthMax, depth);
      const x =
        depth < COLUMNS.length
          ? COLUMNS[depth]
          : COLUMNS[2] + (depth - 2) * 230;
      nodes.push({
        id: a.key,
        kind: "agent",
        x,
        y: row * NODE_PITCH + NODE_HEIGHT / 2 + 2,
        agent: a,
        label: a.name,
      });
      row += 1;
      for (const c of kids(a.key)) {
        edges.push({ from: a.key, to: c.key, active: c.state === "working" });
        place(c, depth + 1);
      }
    };
    for (const r of roots) {
      edges.push({
        from: `folder:${folder}`,
        to: r.key,
        active: r.state === "working",
      });
      place(r, 1);
    }
    const f = view.folders.find((x) => x.folder === folder);
    nodes.push({
      id: `folder:${folder}`,
      kind: "folder",
      x: COLUMNS[0],
      y: ((start + row - 1) * NODE_PITCH + NODE_HEIGHT) / 2 + 2,
      label:
        f?.label?.name ?? (folder ? (f?.place ?? folder) : "Unknown folder"),
    });
  }
  const width =
    (depthMax < COLUMNS.length
      ? COLUMNS[depthMax]
      : COLUMNS[2] + (depthMax - 2) * 230) + 230;
  return { nodes, edges, width, height: Math.max(row, 1) * NODE_PITCH + 24 };
}

export function errorText(e: unknown) {
  const code = e instanceof Error ? e.message : String(e);
  const known: Record<string, string> = {
    unknown_agent: "That agent is no longer in the watch list.",
    invalid_name: "Use a shorter name without special characters.",
    invalid_task: "Use a shorter task.",
    invalid_sprite: "Pick one of the sprites shown.",
    invalid_color: "Pick one of the colors shown.",
    too_many_labels: "Too many saved names. Forget some finished agents first.",
    invalid_tags: "Use up to 6 short tags.",
    invalid_pinned: "Couldn’t change the pin. Try again.",
    unavailable: "Pigeon isn't running. Start it and try again.",
    no_control:
      "This agent's hooks don't take controls. Run pigeon watch setup claude --control.",
    agent_finished: "That agent has finished.",
    too_many_messages: "Five messages are already waiting. Wait for the agent to take them.",
    already_delivered: "The agent already received that message.",
    already_answered: "That request is already answered or gone.",
    ask_too_long: "Too long to show in full here. Read and allow it in the agent's terminal.",
    no_terminal: "Pigeon doesn't know that agent's terminal yet.",
    focus_failed: "Couldn't show that terminal. It may be closed.",
    invalid_text: "Write a message of 2000 characters or fewer.",
    no_transcript: "Couldn't find this agent's transcript.",
  };
  return known[code] ?? (code.length < 120 ? code : "Something went wrong.");
}
