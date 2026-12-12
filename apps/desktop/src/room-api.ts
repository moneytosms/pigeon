// Shared only by the opt-in live page. No endpoints or authority are taken
// from invitations; no cookies, redirects, persistent storage or telemetry.
import { validRelayOrigin } from "./relay-origin.ts";
const localCompanion =
  typeof __PIGEON_COMPANION__ !== "undefined" && __PIGEON_COMPANION__;
export type Mode = "host" | "server" | "relay";
type Status = "pending" | "approved";
export type Member = { member: string; key: string; status: Status };
export type Box = { seq: number; from: string; to: string; box: string };
export type Poll = {
  mode: Mode;
  owner: string;
  expires: number;
  status: Status;
  members: Member[];
  messages: Box[];
};
type Credentials = { room: string; member: string; token: string; expires: number };
export type Created = Credentials & { invite: string };
export type Joined = Credentials & { owner: string; ownerKey: string; mode: Mode };
type Endpoints = {
  create: [{ mode: Mode; key: string }, Created];
  join: [{ room: string; invite: string; key: string }, Joined];
  poll: [{ after: number }, Poll];
  approve: [{ member: string }, { ok: true }];
  remove: [{ member: string }, { ok: true }];
  send: [{ to: string; box: string }, { seq: number }];
  invite: [Record<string, never>, { invite: string }];
  leave: [Record<string, never>, { ok: true }];
  close: [Record<string, never>, { ok: true }];
};
type Endpoint = keyof Endpoints;

function check(value: unknown): asserts value {
  if (!value) throw Error("Invalid room data");
}

export function to64(bytes: Uint8Array): string {
  let raw = "";
  for (let i = 0; i < bytes.length; i += 4096) {
    raw += String.fromCharCode(...bytes.subarray(i, i + 4096));
  }
  return btoa(raw).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
}

export function from64(text: string): Uint8Array<ArrayBuffer> {
  check(typeof text === "string" && text.length <= 65536 && /^[a-zA-Z0-9_-]+$/.test(text));
  const bytes = Uint8Array.from(atob(text.replaceAll("-", "+").replaceAll("_", "/")), c => c.charCodeAt(0));
  check(to64(bytes) === text);
  return bytes;
}

export function randomKey(): string {
  return to64(crypto.getRandomValues(new Uint8Array(32)));
}

const utf8 = new TextEncoder();
async function keyFor(secret: string, usage: KeyUsage) {
  const raw = from64(secret);
  check(raw.length === 32);
  return crypto.subtle.importKey("raw", raw, "AES-GCM", false, [usage]);
}

export async function seal(key: string, aad: string, text: string): Promise<string> {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const plain = utf8.encode(text);
  check(plain.length > 0 && plain.length <= 49152 - 28);
  const ciphertext = await crypto.subtle.encrypt(
    { name: "AES-GCM", iv, additionalData: utf8.encode(aad), tagLength: 128 },
    await keyFor(key, "encrypt"), plain,
  );
  const bytes = new Uint8Array(iv.length + ciphertext.byteLength);
  bytes.set(iv);
  bytes.set(new Uint8Array(ciphertext), iv.length);
  return to64(bytes);
}

export async function open(key: string, aad: string, box: string): Promise<string> {
  const data = from64(box);
  check(data.length > 28);
  const plain = await crypto.subtle.decrypt(
    { name: "AES-GCM", iv: data.subarray(0, 12), additionalData: utf8.encode(aad), tagLength: 128 },
    await keyFor(key, "decrypt"), data.subarray(12),
  );
  return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(plain);
}

type Row = Record<string, unknown>;
function fields(value: unknown, names: string): asserts value is Row {
  const keys = names.split(" ");
  check(value && typeof value === "object" && !Array.isArray(value) &&
    keys.length === Object.keys(value).length && keys.every(k => Object.hasOwn(value, k)));
}
const id = (s: unknown) => typeof s === "string" && s.length === 43 && from64(s).length === 32;
const mode = (m: unknown) => m === "server" || m === "host" || m === "relay";
const status = (s: unknown) => s === "pending" || s === "approved";
const encoded = (s: unknown, limit: number) =>
  typeof s === "string" && s.length >= 16 && s.length <= limit && /^[a-zA-Z0-9_-]+$/.test(s);
const positive = (n: unknown) => typeof n === "number" && Number.isSafeInteger(n) && n > 0;

function validate(name: Endpoint, v: unknown) {
  // Fixed marker in the authenticated context; liveness is renewed separately.
  if (name === "create" || name === "join") {
    fields(v, name === "create" ? "room member token invite expires" : "room member token owner ownerKey mode expires");
    check(id(v.room) && id(v.member) && id(v.token) && v.expires === 0);
    check(name === "create" ? id(v.invite) : id(v.owner) && encoded(v.ownerKey, 4096) && mode(v.mode));
  } else if (name === "poll") {
    fields(v, "mode owner expires status members messages");
    check(mode(v.mode) && id(v.owner) && v.expires === 0 && status(v.status));
    check(Array.isArray(v.members) && v.members.length <= 10);
    check(Array.isArray(v.messages) && v.messages.length <= 16);
    const unique = new Set<string>();
    for (const m of v.members) {
      fields(m, "member key status");
      check(id(m.member) && status(m.status) && encoded(m.key, 4096));
      unique.add(String(m.member));
    }
    check(unique.size === v.members.length);
    for (const b of v.messages) {
      fields(b, "seq from to box");
      check(positive(b.seq) && id(b.from) && id(b.to) && encoded(b.box, 65536));
    }
  } else if (name === "send") {
    fields(v, "seq");
    check(positive(v.seq));
  } else if (name === "invite") {
    fields(v, "invite");
    check(id(v.invite));
  } else {
    fields(v, "ok");
    check(v.ok === true);
  }
}

async function readBounded(response: Response): Promise<unknown> {
  check(response.ok && response.headers.get("content-type")?.split(";")[0] === "application/json");
  const reader = response.body?.getReader();
  check(reader);
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let size = 0, text = "";
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.byteLength;
    check(size <= 1_120_000); // 16 max envelopes plus the bounded roster
    text += decoder.decode(value, { stream: true });
  }
  return JSON.parse(text + decoder.decode());
}

// Only an explicit rejection is recoverable. A timeout or ambiguous transport
// failure may have queued the envelope and must never be blindly retried.
export class RelayRefusal extends Error {
  readonly status: number;
  constructor(status: number) {
    super("Relay refused operation");
    this.status = status;
  }
}
export const request = makeRequest();

export function relayRequest(origin: string) {
  check(validRelayOrigin(origin, location.origin, localCompanion));
  return makeRequest(origin);
}

function makeRequest(origin?: string) {
  return async function call<N extends Endpoint>(
    name: N, payload: Endpoints[N][0], token?: string, signal?: AbortSignal,
  ): Promise<Endpoints[N][1]> {
    const controller = new AbortController();
    const stop = () => controller.abort();
    const timer = setTimeout(stop, 8000);
    signal?.addEventListener("abort", stop, { once: true });
    try {
      check(!signal?.aborted);
      if (origin !== undefined) check(validRelayOrigin(origin, location.origin, localCompanion));
      else check(/^http:\/\/127\.0\.0\.1:\d{1,5}$/.test(location.origin));
      check(["create","join","poll","approve","remove","send","invite","leave","close"].includes(name));
      const headers: Record<string, string> = { "Content-Type": "application/json" };
      if (name === "create" || name === "join") check(token === undefined);
      else {
        check(id(token));
        headers.Authorization = "Bearer " + token;
      }
      if (name === "create") check(("mode" in payload && payload.mode === "relay") === (origin !== undefined));
      const response = await fetch((origin ?? "") + "/api/" + name, {
        method: "POST", headers, body: JSON.stringify(payload), signal: controller.signal,
        referrerPolicy: origin ? "no-referrer" : "strict-origin", mode: origin ? "cors" : "same-origin", credentials: "omit",
        keepalive: !!origin && (name === "leave" || name === "close"),
        cache: "no-store", redirect: "error",
      });
      if (origin && (response.status === 403 || response.status === 409)) {
        throw new RelayRefusal(response.status);
      }
      const value = await readBounded(response);
      validate(name, value);
      if (name === "join" || name === "poll") {
        check(((value as Poll | Joined).mode === "relay") === (origin !== undefined));
      }
      return value as Endpoints[N][1];
    } catch (error) {
      if (error instanceof RelayRefusal) throw error;
      throw Error("Room request unavailable");
    } finally {
      clearTimeout(timer);
      signal?.removeEventListener("abort", stop);
      stop();
    }
  };
}
