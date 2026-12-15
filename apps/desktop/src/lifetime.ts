// Room end times and invite lifetimes. The daemon accepts only these presets.
export type EndPreset = "none" | "24h" | "48h" | "7d";
export const END_PRESETS: { value: EndPreset; label: string; seconds: number }[] = [
  { value: "none", label: "No end", seconds: 0 },
  { value: "24h", label: "24 hours", seconds: 24 * 3600 },
  { value: "48h", label: "48 hours", seconds: 48 * 3600 },
  { value: "7d", label: "7 days", seconds: 7 * 24 * 3600 },
];
export function endPreset(value: string): EndPreset {
  return END_PRESETS.some((p) => p.value === value) ? (value as EndPreset) : "none";
}
// Invite lifetimes in seconds, within the daemon's 5 minutes to 7 days.
export const INVITE_DEFAULT = 24 * 3600;
export const INVITE_PRESETS: { seconds: number; label: string }[] = [
  { seconds: 3600, label: "1 hour" },
  { seconds: INVITE_DEFAULT, label: "24 hours" },
  { seconds: 7 * 24 * 3600, label: "7 days" },
];
export function invitePreset(seconds: number) {
  return INVITE_PRESETS.find((p) => p.seconds === seconds)?.seconds ?? INVITE_DEFAULT;
}

// A short, rounded-down distance to a moment, e.g. "in 23 hours".
export function timeLeft(at: number, now: number): string {
  const left = Math.floor(at - now);
  if (left <= 0) return "now";
  const unit = (n: number, word: string) => `in ${n} ${word}${n === 1 ? "" : "s"}`;
  if (left < 3600) return unit(Math.max(1, Math.floor(left / 60)), "minute");
  if (left < 2 * 86400) return unit(Math.floor(left / 3600), "hour");
  return unit(Math.floor(left / 86400), "day");
}

// The room header line for a scheduled end, or undefined when none.
export function endLine(ends: number | null | undefined, now: number) {
  if (typeof ends !== "number" || !Number.isFinite(ends) || ends <= 0) return;
  return ends <= now ? "Room ended" : "Room ends " + timeLeft(ends, now);
}
