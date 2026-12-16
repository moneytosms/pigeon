// The agent-built board: settings, the last design and the run log, as the
// daemon returns them. Pigeon draws the design; the agent writes no markup.
import type { MetricName } from "./board-model.ts";

export const PROVIDERS = ["claude", "codex", "opencode", "agy"] as const;

export type AgentCard = {
  key: string;
  title: string;
  state: "open" | "in_progress" | "done";
  url?: string | null;
  number?: number | null;
  labels?: string[];
};

export type AgentLane = {
  name: string;
  count: number;
  done: number;
  percent: number;
  show: MetricName[];
  groups: { name: string; count: number; items: AgentCard[] }[];
  missing_goals: string[];
  metrics: {
    finish: import("./board-model.ts").Finish;
    prs: number | null;
    blocked: { count: number };
    quiet: { count: number; days: number };
    closed: { start: number; count: number }[];
  };
};

export type AgentRun = {
  at: number;
  trigger: "owner" | "timer";
  outcome: string;
  provider?: string;
  repeat: number;
};

export type AgentBoardView = {
  enabled: boolean;
  provider: string | null;
  every: number;
  every_options: number[];
  runs_per_day: number;
  instruction: string;
  unattended: boolean | null;
  /** The board's own switch for timed runs without the owner. */
  unattended_on?: boolean;
  /** Whether autonomy cleared this provider at its installed version. */
  provider_cleared?: boolean | null;
  sends: string;
  pending: boolean;
  paused: string | null;
  next_at: number | null;
  spec_at: number | null;
  changed: boolean;
  board: { title: string; notes: string[]; lanes: AgentLane[] } | null;
  runs: AgentRun[];
  outcome?: string;
};

/** What turning the schedule on costs, said before it is turned on. */
export function quotaText(v: AgentBoardView, provider = v.provider): string {
  const who = provider ?? "your agent";
  const quota = provider ? `your ${provider}` : "your agent’s";
  return `Asks ${who} up to ${v.runs_per_day} times a day (every ${v.every} minutes while Pigeon runs), skipped when the board hasn't changed. Each run uses ${quota} quota.`;
}

/** Reasons a failed run can store. Anything else is shown as a generic failure. */
const FAILED_CODES = [
  "busy",
  "cancelled",
  "invalid_answer",
  "invalid_spec",
  "agent_board_unavailable",
  "provider_unavailable",
  "provider_failed",
];

export function runText(run: AgentRun): string {
  const who = run.trigger === "owner" ? "You ran it" : "Timed run";
  const times = run.repeat > 0 ? ` (${run.repeat + 1} times)` : "";
  if (run.outcome === "updated") return `${who}: redesigned${times}`;
  if (run.outcome === "unchanged") return `${who}: nothing changed${times}`;
  if (run.outcome === "needs_owner") return `${who}: waiting for you${times}`;
  if (run.outcome === "paused")
    return `${who}: paused with teammate asks${times}`;
  if (run.outcome.startsWith("failed")) {
    const code = run.outcome.slice("failed:".length);
    const reason = agentError(
      FAILED_CODES.includes(code) ? code : "provider_failed",
    );
    return `${who}: failed${times}. ${reason}`;
  }
  return `${who}: ${run.outcome}${times}`;
}

/** One line on where the schedule stands. */
export function scheduleText(v: AgentBoardView): string {
  if (v.paused === "failed_3_times")
    return "Turned off after 3 failed runs in a row.";
  if (!v.enabled) return "Schedule off. It runs only when you press Run now.";
  const base = `On, every ${v.every} minutes with ${v.provider}.`;
  if (v.unattended === true) return `${base} Timed runs go without you.`;
  if (v.unattended_on)
    return `${base} Timed runs wait for you until you clear ${v.provider} under When teammates ask.`;
  if (v.unattended === false)
    return `${base} Timed runs wait for you to press Run now.`;
  return base;
}

/** What letting timed runs go without the owner means, said before it is on. */
export function unattendedText(v: AgentBoardView): string {
  const who = v.provider ?? "your agent";
  return `Timed redesigns would ask ${who} up to ${v.runs_per_day} times a day without waiting for you. They still skip when nothing changed and stop while asks are paused. ${who} must also be cleared under When teammates ask.`;
}

export function agentError(code: string): string {
  const known: Record<string, string> = {
    no_provider: "Pick a provider first.",
    confirm_quota: "Check the run count, then turn it on again.",
    busy: "A redesign is already running.",
    cancelled: "The redesign was cancelled before your agent answered.",
    invalid_answer:
      "Your agent's answer was empty or too long, so the last design stays.",
    invalid_spec: "Your agent's design wasn't usable, so the last one stays.",
    agent_board_unavailable:
      "Pigeon couldn't prepare the folder your agent runs in.",
    provider_unavailable: "That provider isn't available here.",
    provider_failed:
      "Your agent didn't finish the design. Check it is installed and signed in.",
  };
  return known[code] ?? code;
}
