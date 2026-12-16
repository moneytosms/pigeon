// Which optional room features the connected daemon offers. The desktop shell
// and the owner web view both forward requests through the daemon's view
// allowlist, so one probe per feature answers the end-to-end question: can
// this window use the operation? Each probe is a request the daemon refuses
// or answers without changing anything: it names a room that cannot exist, or
// uses an operation that only reads.
import type { API, Request } from "./view-api.ts";

export type Feature =
  "channels" | "topics" | "replies" | "lifetime" | "inviteExpiry" | "roomPause";
export type Capabilities = Record<Feature, boolean>;

export const NONE: Capabilities = {
  channels: false,
  topics: false,
  replies: false,
  lifetime: false,
  inviteExpiry: false,
  roomPause: false,
};

// 32 hex characters, the shape of a room ID, but never a real room.
const NO_ROOM = "0".repeat(32);

export const PROBES: Record<Feature, Request> = {
  // Reads a channel list; an unknown room is refused.
  channels: { op: "channels", room: NO_ROOM },
  // Reads pins; an unknown room has an empty #general.
  topics: { op: "pins", room: NO_ROOM },
  // Empty text to an unknown room is refused before anything is stored.
  replies: { op: "send", room: NO_ROOM, text: "", reply_to: NO_ROOM },
  // Only the host of an open room can extend it; an unknown room is refused.
  lifetime: { op: "room_extend", room: NO_ROOM, ends: "24h" },
  // Only a room's host may invite; an unknown room is refused.
  inviteExpiry: { op: "invite", room: NO_ROOM, expires: 300 },
  // An invalid room ID is refused before any setting changes. (A well-formed
  // unknown ID would be remembered as cleared, so this one is malformed.)
  roomPause: { op: "ask_clear", room: "probe" },
};

// Refusals that mean the request never reached a handler that knows the
// operation: the view allowlist (desktop: invalid_request, web: HTTP 403,
// reported as unavailable), an older daemon (unsupported), or an older
// daemon rejecting an unknown field (invalid). A daemon that is busy,
// stopping or not set up yet says nothing either way; probe again later.
const MISSING = new Set([
  "invalid_request",
  "unavailable",
  "unsupported",
  "invalid",
  "unauthorized",
  "disconnected",
  "name_required",
  "busy",
  "stopping",
]);

export function errorCode(error: unknown): string {
  if (error instanceof Error) return error.message;
  return typeof error === "string" ? error : "";
}

const PLAIN_ERRORS: Record<string, string> = {
  invalid_folder: "Check each folder. Use an existing direct path, not a symlink, home directory or filesystem root.",
  duplicate_folder: "A folder appears more than once in this selection.",
  folder_count: "Choose between one and eight folders in total.",
  duplicate_project: "That project name is already in use.",
  invalid_project_name: "Use a short project name without paths or commas.",
  project_in_use: "Project access changed. Reopen Your pigeon to review it.",
  unknown_project: "This project changed. Reopen Your pigeon to refresh the list.",
  too_many_projects: "The library contains 64 projects. Remove an unused one first.",
  codex_auth_file_missing:
    "Codex keeps its sign-in in the system keychain, which Pigeon can't use yet. Sign in with a file login (codex login) to use Codex here.",
  invalid_frame: "Pigeon received an invalid response. Try again.",
  no_provider: "No provider is set up yet. Add one in Settings.",
  room_unavailable:
    "This room is unavailable. Check your connection and try again.",
  unavailable: "This feature is unavailable right now.",
  disconnected: "Pigeon is disconnected. Reconnect and try again.",
  unauthorized: "This action is not allowed.",
};

export function plainError(error: unknown): string {
  const code = errorCode(error);
  return PLAIN_ERRORS[code] ?? "Something went wrong. Try again.";
}

// A success or any other refusal means a handler for the operation ran.
export function supported(outcome: { ok: true } | { error: unknown }): boolean {
  if ("ok" in outcome) return true;
  const code = errorCode(outcome.error);
  return code !== "" && !MISSING.has(code);
}

export async function detect(api: API): Promise<Capabilities> {
  const features = Object.keys(PROBES) as Feature[];
  const results = await Promise.all(
    features.map((feature) =>
      api(PROBES[feature]).then(
        () => supported({ ok: true }),
        (error: unknown) => supported({ error }),
      ),
    ),
  );
  const found = { ...NONE };
  features.forEach((feature, i) => (found[feature] = results[i]));
  // Topics and pins live inside channel lists.
  found.topics &&= found.channels;
  return found;
}

export function sameCapabilities(a: Capabilities, b: Capabilities) {
  return (Object.keys(NONE) as Feature[]).every((f) => a[f] === b[f]);
}
