// The same UI talks to two owner-local transports. Neither accepts a shell
// command, provider executable, credential, arbitrary URL or file operation.
export type Presence = { status: string; mode: "available" | "dnd" | "auto"; working: boolean };
export type Person = {
  id: string;
  name: string;
  mine?: boolean;
  guest?: boolean;
  online?: boolean;
  presence?: Presence;
  /** Host view only: this member's Pigeon is too old for the room. */
  outdated?: boolean;
};
export type Room = {
  id: string;
  name: string;
  owner: boolean;
  mine?: string;
  state:
    | "open"
    | "pending"
    | "declined"
    | "offline"
    | "removed"
    | "leaving"
    | "left"
    | "ended";
  // Unix seconds of a scheduled end, null for none; absent on older daemons.
  ends?: number | null;
  /** Joiner view only: a version mismatch with the host stops syncing. */
  compat?: "host_outdated" | "update_required";
  /** Host away, but members still reach each other on a live signed roster. */
  direct?: boolean;
  members: Person[];
  pending: Person[];
  unread?: number;
  mentions?: number;
  first_unread?: string | null;
};
export type Message = {
  id: string;
  room: string;
  author: string;
  name: string;
  text: string;
  at: number;
  kind: "human" | "pigeon" | "ask_status";
  reply_to?: string;
  target?: string;
  // The resolved channel ID on daemons with channels.
  channel?: string;
  mine: boolean;
  delivered: boolean;
};
export type Provider = {
  id: string;
  installed: boolean;
  version: string | null;
  signed_in: boolean | null;
  sign_in: string;
  approval_only: boolean;
};
export type Session = {
  id: string;
  project: string;
  state: "running" | "recent";
  at: number;
};
export type Inbox = {
  id: string;
  request_id: string;
  room: string;
  asker: string;
  question: string;
  answer: string | null;
  at: number;
  automatic: boolean;
  held?: string | null;
  /** The pigeon marked its draft for the owner to see first. */
  needs_owner?: boolean;
  status:
    | "checking"
    | "running"
    | "review"
    | "publishing"
    | "sent"
    | "declined"
    | "failed";
};
export type Settings = {
  library?: import("./room-projects.tsx").Project[];
  projects?: string[] | null;
  configured: boolean;
  provider: string;
  project: string;
  paused: boolean;
  // This room's own pause, on daemons with per-room pause.
  room_paused?: boolean;
  trusted: string[];
  profile?: import("./pigeon-room-profile.tsx").RoomPigeonProfile;
};
export type Autonomy = {
  paused: boolean;
  cleared: Record<string, string>;
  sent_last_hour: number;
  cap_per_hour: number;
  rooms: {
    room: string;
    provider: string;
    level: "ask" | "draft" | "auto";
    holds: number;
    stepped_down: boolean;
    provider_cleared: boolean;
  }[];
};
export type Request = { op: string; [key: string]: string | boolean | number | string[] };
export type API = <T>(request: Request) => Promise<T>;

export function transport(): API {
  if (import.meta.env.MODE === "browser") {
    // One bearer capability per local browser process; no persistent storage.
    const code = location.hash.slice(1);
    history.replaceState(null, "", location.pathname);
    const session = async () => {
      if (!/^[a-f0-9]{64}$/.test(code)) throw Error("unauthorized");
      const result = await fetch("/session", {
        method: "POST",
        credentials: "omit",
        cache: "no-store",
        redirect: "error",
        headers: {
          "Content-Type": "application/json",
          Authorization: "Bearer " + code,
        },
        signal: AbortSignal.timeout(5000),
      });
      if (!result.ok) throw Error("unauthorized");
      return (await result.json()).token as string;
    };
    let key: Promise<string> | undefined;
    return async <T>(request: Request) => {
      const token = await (key ??= session());
      if (!/^[a-f0-9]{64}$/.test(token)) throw Error("unauthorized");
      const r = await fetch("/api", {
        method: "POST",
        credentials: "omit",
        cache: "no-store",
        redirect: "error",
        headers: {
          "Content-Type": "application/json",
          Authorization: "Bearer " + token,
        },
        body: JSON.stringify(request),
        signal: AbortSignal.timeout(125_000),
      });
      if (!r.ok) throw Error("unavailable");
      const result = await r.json();
      if (!result.ok) throw Error(result.error);
      return result.data as T;
    };
  }
  const native = (
    window as Window & {
      __TAURI_INTERNALS__?: {
        invoke: (
          command: string,
          args: { request: Request },
        ) => Promise<unknown>;
      };
    }
  ).__TAURI_INTERNALS__;
  return async <T>(request: Request) => {
    if (!native) throw Error("unavailable");
    return (await native.invoke("workspace", { request })) as T;
  };
}

export function initials(name: string) {
  return name
    .trim()
    .split(/\s+/)
    .slice(0, 2)
    .map((word) => word.replace(/[^\p{L}\p{N}]/gu, "")[0] ?? "")
    .join("")
    .toUpperCase();
}
export function time(at: number, date = false) {
  const instant = new Date(at * 1000);
  if (Number.isNaN(instant.valueOf())) return "";
  return instant.toLocaleString(undefined, {
    ...(date ? { month: "short", day: "numeric" } : {}),
    hour: "numeric",
    minute: "2-digit",
  });
}
