// Shapes returned by the daemon's `usage` op and the helpers the Usage panel
// needs. Display only: the daemon reads the logs and does the math.
export type Tokens = {
  input: number;
  output: number;
  cache_read: number;
  cache_5m: number;
  cache_1h: number;
  reasoning: number;
};
export type Totals = {
  calls: number;
  tokens: Tokens;
  cost: number;
  unpriced: number;
};
export type Bucket = { label: string; start: number } & Totals;
export type ModelRow = {
  provider: "claude" | "codex";
  model: string;
  priced: boolean;
} & Totals;
export type LimitView = {
  provider: "claude" | "codex";
  window_minutes: number;
  used_percent: number;
  resets_at: number;
  elapsed_percent: number;
  pace: "ahead" | "on" | "under" | "reset";
};
export type Alert =
  | {
      kind: "limit";
      provider: string;
      window_minutes: number;
      used_percent: number;
    }
  | { kind: "cost_spike"; today: number; baseline: number }
  | { kind: "context"; provider: string; fill_percent: number };
export type AskStats = {
  asked: number;
  drafted: number;
  sent: number;
  automatic: number;
  declined: number;
  failed: number;
  average_draft_secs: number | null;
  failure_percent: number | null;
  alert: boolean;
};
export type UsageSettings = {
  enabled: boolean;
  claude: boolean;
  codex: boolean;
  limit_alert: number;
  otel: boolean;
  otel_port: number;
};
export type UsageView =
  | { enabled: false; settings: UsageSettings }
  | {
      enabled: true;
      settings: UsageSettings;
      today: Totals;
      week: Totals;
      days: Bucket[];
      hours: Bucket[];
      models: ModelRow[];
      block: ({ active: boolean; cost_per_hour: number; projected_cost: number } & Totals) | null;
      limits: LimitView[];
      alerts: Alert[];
      asks: AskStats | null;
      otel: { today: Record<string, number>; week: Record<string, number> } | null;
      truncated: boolean;
      generated_at: number;
    };

/** Seconds east of UTC, as the daemon's `offset` wants it. */
export function offsetNow(date = new Date()): number {
  return -date.getTimezoneOffset() * 60;
}

export function tokenCount(t: Tokens | undefined): number {
  if (!t) return 0;
  return t.input + t.output + t.cache_read + t.cache_5m + t.cache_1h;
}

export function compact(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)}B`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)}M`;
  if (n >= 1e3) return `${(n / 1e3).toFixed(1)}K`;
  return String(Math.round(n));
}

export function dollars(n: number): string {
  return `$${n.toFixed(2)}`;
}

export function windowName(minutes: number): string {
  if (minutes >= 7 * 24 * 60) return "Weekly";
  if (minutes >= 60) return `${Math.round(minutes / 60)}-hour`;
  return `${minutes}-minute`;
}

export function paceText(pace: LimitView["pace"]): string {
  switch (pace) {
    case "ahead":
      return "using faster than the window passes";
    case "under":
      return "room to spare";
    case "reset":
      return "window has reset";
    default:
      return "on pace";
  }
}

export function alertText(a: Alert): string {
  switch (a.kind) {
    case "limit":
      return `${a.provider} ${windowName(a.window_minutes).toLowerCase()} limit is at ${Math.round(a.used_percent)}%`;
    case "cost_spike":
      return `Today's ${dollars(a.today)} is over twice the 7-day average of ${dollars(a.baseline)}`;
    case "context":
      return `A ${a.provider} session is ${Math.round(a.fill_percent)}% through its context window`;
  }
}

/** Bar heights for a series, as percent of its largest value. */
export function heights(values: number[]): number[] {
  const top = Math.max(0, ...values);
  return values.map((v) => (top > 0 ? Math.round((v / top) * 100) : 0));
}
