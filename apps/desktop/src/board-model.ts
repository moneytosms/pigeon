// Shapes returned by the daemon's board ops, and the small helpers the
// panel needs. Everything here is display only: the daemon owns the data.
export type BoardState = "open" | "in_progress" | "done";
export type BoardSource =
  | "milestone"
  | "label"
  | "repo"
  | "project"
  | "file"
  | "list";
export type BoardGoal = {
  id: string;
  name: string;
  source: BoardSource;
  repo?: string;
  milestone?: string;
  label?: string;
  owner?: string;
  number?: number;
  path?: string;
  items?: number;
};
export type BoardItem = {
  key: string;
  title: string;
  state: BoardState;
  url?: string | null;
  number?: number | null;
  assignees: string[];
  updated_at?: number | null;
  closed_at?: number | null;
};
export type BoardLane = {
  goal: string;
  name: string;
  items: BoardItem[];
  error?: string | null;
};
export type Counts = {
  open: number;
  in_progress: number;
  done: number;
  total: number;
  percent: number;
};
export type BoardCard = {
  lane: string;
  goal: string;
  key: string;
  title: string;
  url?: string | null;
  number?: number | null;
  assignees: string[];
  updated_at?: number | null;
};
export type BoardView = {
  goals: BoardGoal[];
  lanes: BoardLane[];
  progress: {
    lanes: (Counts & { goal: string; name: string; error?: string | null })[];
    overall: Counts;
  };
  kanban: {
    columns: {
      state: BoardState;
      title: string;
      count: number;
      items: BoardCard[];
    }[];
  };
  activity: (BoardCard & {
    event: "done" | "in_progress" | "updated";
    at: number;
  })[];
  metrics?: LaneMetrics[];
  fetched_at: number | null;
  refreshing: boolean;
  stale_after: number;
};

const errors: Record<string, string> = {
  not_checked_yet: "Not checked yet.",
  github_cli_missing: "Install the GitHub CLI (gh) to read GitHub goals.",
  github_signed_out: "Sign in to GitHub with: gh auth login",
  github_needs_project_scope:
    "Projects need one more permission: gh auth refresh -s read:project",
  github_rate_limited: "GitHub's rate limit was reached. Try again later.",
  github_not_found: "Not found on GitHub, or you don't have access.",
  github_offline: "GitHub can't be reached right now.",
  github_timeout: "GitHub took too long. Try again.",
  milestone_not_found: "No milestone with that title.",
  project_not_found: "Project not found, or you don't have access.",
  file_unavailable: "The roadmap file can't be read.",
  file_too_large: "The roadmap file is over 256 KiB.",
  board_rename_failed: "The item title couldn't be changed.",
  item_not_found: "That item is no longer on the board.",
  not_list_goal: "Only items in Pigeon's own lists can be changed.",
  not_a_list: "Only items in Pigeon's own lists can be changed.",
  invalid_text: "Enter a title between 1 and 200 characters.",
  goal_not_found: "That goal is no longer on the board.",
  invalid_state: "Choose To do, Doing or Done.",
  board_unavailable: "The board is busy. Try again.",
};

export function errorText(code: string | null | undefined) {
  if (!code) return "";
  return errors[code] ?? "This goal couldn't be read.";
}

export function ago(at: number | null | undefined, now = Date.now() / 1000) {
  if (!at) return "";
  const s = Math.max(0, Math.floor(now - at));
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)}m ago`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ago`;
  return `${Math.floor(s / 86400)}d ago`;
}

// Only GitHub links open, matching what the daemon keeps.
export function safeLink(url: string | null | undefined) {
  return url && url.startsWith("https://github.com/") ? url : undefined;
}

export function stale(view: BoardView, now = Date.now() / 1000) {
  const remote = view.goals.some((g) => g.source !== "list");
  if (!remote) return false;
  return view.fetched_at == null || now - view.fetched_at >= view.stale_after;
}

export type GoalForm = {
  source: Exclude<BoardSource, "file">;
  repo: string;
  target: string;
  name: string;
};

// Turns the add-goal form into a board_add request, or an error to show.
export function addRequest(
  form: GoalForm,
): { op: "board_add"; [key: string]: string } | string {
  const repo = form.repo.trim();
  const target = form.target.trim();
  const name = form.name.trim();
  const repoOk = /^[A-Za-z0-9-]{1,39}\/[A-Za-z0-9._-]{1,100}$/.test(repo);
  const req: { op: "board_add"; [key: string]: string } = {
    op: "board_add",
    source: form.source,
  };
  switch (form.source) {
    case "milestone":
    case "label":
      if (!repoOk) return "Enter the repository as owner/name.";
      if (!target)
        return form.source === "milestone"
          ? "Enter the milestone title."
          : "Enter the label.";
      req.repo = repo;
      req[form.source] = target;
      break;
    case "repo":
      if (!repoOk) return "Enter the repository as owner/name.";
      req.repo = repo;
      break;
    case "project":
      if (!/^[A-Za-z0-9-]{1,39}$/.test(repo))
        return "Enter the project's owner (a user or organization).";
      if (!/^[1-9][0-9]{0,8}$/.test(target))
        return "Enter the project number from its address.";
      req.owner = repo;
      req.number = target;
      break;
    case "list":
      if (!name) return "Name the list.";
      break;
  }
  if (name) req.name = name;
  return req;
}

export type MetricName =
  | "percent"
  | "closed"
  | "finish"
  | "prs"
  | "blocked"
  | "quiet";
export const METRICS: { name: MetricName; label: string }[] = [
  { name: "percent", label: "% done" },
  { name: "closed", label: "Closed per week" },
  { name: "finish", label: "Estimated finish" },
  { name: "prs", label: "Open pull requests" },
  { name: "blocked", label: "Blocked" },
  { name: "quiet", label: "Gone quiet" },
];
type Sample = {
  key: string;
  title: string;
  url?: string | null;
  number?: number | null;
};
export type Finish = {
  status: "range" | "beyond_horizon" | "not_enough_history" | "done" | "empty";
  earliest?: number;
  latest?: number;
  per_week?: number;
  closed_recent: number;
  window_days: number;
  min_closed: number;
  remaining: number;
  sized: boolean;
};
export type LaneMetrics = {
  goal: string;
  name: string;
  show: MetricName[];
  closed: { start: number; count: number }[];
  finish: Finish;
  prs: number | null;
  blocked: { count: number; items: Sample[] };
  quiet: { count: number; days: number; items: Sample[] };
  guess: { text: string; at: number } | null;
};

const MONTHS = [
  "Jan",
  "Feb",
  "Mar",
  "Apr",
  "May",
  "Jun",
  "Jul",
  "Aug",
  "Sep",
  "Oct",
  "Nov",
  "Dec",
];

/** `Jan 8` in the viewer's own time zone. */
export function shortDate(at: number): string {
  const d = new Date(at * 1000);
  return `${MONTHS[d.getMonth()]} ${d.getDate()}`;
}

/** The estimated finish in words, always with its basis. */
export function finishText(f: Finish): string {
  switch (f.status) {
    case "range":
    case "beyond_horizon":
      return `${shortDate(f.earliest ?? 0)} to ${shortDate(f.latest ?? 0)}${
        f.status === "beyond_horizon" ? " or later" : ""
      }`;
    case "not_enough_history":
      return "Not enough history yet";
    case "done":
      return "Every item is closed";
    default:
      return "Nothing to estimate";
  }
}

export function finishBasis(f: Finish): string {
  if (f.status === "range" || f.status === "beyond_horizon")
    return `About ${(f.per_week ?? 0).toFixed(1)} a week, from ${f.closed_recent} closed in the last ${f.window_days} days${f.sized ? ", counted by size" : ""}. An estimate, not a promise.`;
  if (f.status === "not_enough_history")
    return `${f.closed_recent} closed in the last ${f.window_days} days; an estimate needs ${f.min_closed}.`;
  return "";
}

/** Toggles one metric and returns the comma list the daemon takes. */
export function toggleMetric(show: MetricName[], name: MetricName): string {
  const next = show.includes(name)
    ? show.filter((m) => m !== name)
    : METRICS.map((m) => m.name).filter((m) => m === name || show.includes(m));
  return next.length ? next.join(",") : "default";
}

/** Bar heights as percent of the largest value. */
export function heightsOf(values: number[]): number[] {
  const top = Math.max(0, ...values);
  return values.map((v) => (top > 0 ? Math.round((v / top) * 100) : 0));
}
