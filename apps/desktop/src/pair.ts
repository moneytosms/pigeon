// Only the native opt-in window sets this flag. Rust still enforces the
// window capability, phase, ownership, message limits and lease on each call.
export type Pair = {
  phase:
    | "idle"
    | "starting"
    | "hosting"
    | "joining"
    | "review"
    | "open"
    | "blocked";
  code: string | null;
  pin: string | null;
  owner: boolean;
  sending: boolean;
  pending: number;
  expires: number | null;
  messages: { mine: boolean; body: string; delivered: boolean }[];
};
export type Action =
  | {
      type:
        | "status"
        | "reveal"
        | "host"
        | "leave"
        | "deny"
        | "retry"
        | "revoke";
    }
  | { type: "approve"; pin: string }
  | { type: "join"; code: string; pin: string }
  | { type: "send"; body: string };

const shell = window as Window & {
  __PIGEON_PAIRED__?: unknown;
  __TAURI_INTERNALS__?: {
    invoke(command: "paired", args: { action: Action }): Promise<unknown>;
  };
};
export const paired =
  import.meta.env.MODE !== "browser" && shell.__PIGEON_PAIRED__ === true;
export const pinOk = (s: string) => /^[0-9a-f]{64}$/.test(s);
export const codeOk = (s: string) => /^(?:[0-9a-f]{2}){1,512}$/.test(s);
export function bodyOk(s: string) {
  return (
    !!s.trim() &&
    s.length <= 4096 &&
    s.split("\n", 17).length <= 16 &&
    !/[\x00-\x09\x0b-\x1f\x7f-\x9f\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069\ud800-\udfff]/u.test(
      s,
    ) &&
    new TextEncoder().encode(s).length <= 4096
  );
}
export async function request(action: Action): Promise<Pair> {
  if (!paired || !shell.__TAURI_INTERNALS__) throw Error();
  const s = (await shell.__TAURI_INTERNALS__.invoke("paired", {
    action,
  })) as Pair;
  if (
    !s ||
    ![
      "idle",
      "starting",
      "hosting",
      "joining",
      "review",
      "open",
      "blocked",
    ].includes(s.phase) ||
    typeof s.owner !== "boolean" ||
    typeof s.sending !== "boolean" ||
    !Number.isSafeInteger(s.pending) ||
    s.pending < 0 ||
    (s.pin !== null && (typeof s.pin !== "string" || !pinOk(s.pin))) ||
    (s.code !== null && (typeof s.code !== "string" || !codeOk(s.code))) ||
    (s.phase === "open" && (!s.expires || !Number.isSafeInteger(s.expires))) ||
    !Array.isArray(s.messages) ||
    s.messages.length > 40 ||
    !s.messages.every(
      (m) =>
        m &&
        typeof m.mine === "boolean" &&
        typeof m.delivered === "boolean" &&
        typeof m.body === "string" &&
        bodyOk(m.body),
    )
  )
    throw Error();
  return s;
}
