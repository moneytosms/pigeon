// The team board: what this owner shares with a room, the exact update it
// would send, and what teammates shared. Nothing is shared until picked.

export type Level = "off" | "counts" | "items";
export type SummaryMode = "never" | "ask" | "allow";

export type SharedGoal = {
  name: string;
  total: number;
  done: number;
  doing: number;
  blocked: number;
  items?: { t: string; s: "o" | "p" | "d" }[];
  more?: number;
};

export type TeamShareView = {
  room: string;
  level: Level;
  goals: string[];
  summary_mode: SummaryMode;
  summary: string | null;
  proposed: { text: string; at: number } | null;
  available: { id: string; name: string }[];
  preview: {
    update: { v: 1; at: number; goals: SharedGoal[]; summary?: string } | null;
    bytes: number | null;
  };
};

export type TeamPerson = {
  member: string;
  name: string;
  at: number;
  age_secs: number;
  stale: boolean;
  goals: SharedGoal[];
  summary?: string | null;
};

export type TeamBoardView = {
  room: string;
  people: TeamPerson[];
  totals: { total: number; done: number; doing: number; blocked: number };
  stale_after: number;
};

export const LEVELS: { level: Level; label: string }[] = [
  { level: "off", label: "Nothing" },
  { level: "counts", label: "Counts only" },
  { level: "items", label: "Counts and open item titles" },
];

export const SUMMARY_MODES: { mode: SummaryMode; label: string }[] = [
  { mode: "never", label: "Never" },
  { mode: "ask", label: "Ask me first" },
  { mode: "allow", label: "Send as written" },
];

export function shareText(v: TeamShareView): string {
  const names = v.goals
    .map((id) => v.available.find((g) => g.id === id)?.name)
    .filter((n): n is string => !!n);
  if (v.level === "off" || names.length === 0)
    return "You share nothing with this room.";
  const what =
    v.level === "items" ? "counts and open item titles" : "counts only";
  return `You share ${what} for: ${names.join(", ")}.`;
}

export function goalLine(g: SharedGoal): string {
  return `${g.done} of ${g.total} done, ${g.doing} in progress, ${g.blocked} blocked`;
}

export function ageText(p: TeamPerson): string {
  const mins = Math.floor(p.age_secs / 60);
  const when = mins < 1 ? "just now" : mins < 60 ? `${mins} min ago` : `${Math.floor(mins / 60)} h ago`;
  return p.stale ? `${when}, stale` : when;
}

export function toggleGoal(goals: string[], id: string): string[] {
  return goals.includes(id) ? goals.filter((g) => g !== id) : [...goals, id];
}

export function teamError(code: string): string {
  switch (code) {
    case "unknown_goal":
      return "That goal is no longer on your board.";
    case "too_many_goals":
      return "Share at most 10 goals with a room.";
    case "summaries_off":
      return "Turn summaries on for this room first.";
    case "not_found":
      return "That summary is no longer waiting.";
    default:
      return code;
  }
}
