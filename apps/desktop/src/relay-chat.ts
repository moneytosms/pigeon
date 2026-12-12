// The host vouches for the current roster, never for the authorship of a
// forwarded message. A name is only a label. Targets are full key fingerprints.
import { peerKeys, signature } from "./browser-identity.ts";
import type { Address, HostedState } from "./hosted.ts";
import { bodyOk } from "./message.ts";
import { from64, to64 } from "./room-api.ts";

export type Contact = { key: string; name: string; id: string; sign: CryptoKey };
export class BadPacket extends Error {}
export function check(value: unknown): asserts value {
  if (!value) throw new BadPacket("Relay room verification failed");
}
export function nameOk(name: unknown): name is string {
  return typeof name === "string" && name === name.trim() && name === name.normalize("NFC") &&
    /^(?=.{1,32}$)[\p{L}\p{N}][\p{L}\p{M}\p{N} ._'-]*$/u.test(name);
}
export function unpack(text: string) {
  try { return JSON.parse(text); } catch { throw new BadPacket("Invalid message"); }
}
export async function roster(text: string, self: Contact, root: string, previous: Contact[]) {
  const rows = unpack(text);
  check(Array.isArray(rows) && rows.length >= 2 && rows.length <= 10);
  const next: Contact[] = [];
  for (const row of rows) {
    check(Array.isArray(row) && row.length === 2);
    const [key, name] = row;
    check(typeof key === "string" && key.length === 174 && nameOk(name));
    const known = previous.find(c => c.key === key);
    check(!known || known.name === name);
    const { fingerprint: id, sign } = known ? { fingerprint: known.id, sign: known.sign } : await peerKeys(key);
    check(!next.some(c => c.id === id));
    next.push({ name, key, id, sign });
  }
  check(next[0].id === root && next.some(c => c.id === self.id && c.name === self.name));
  return next;
}

const utf8 = new TextEncoder();
const identifier = (s: unknown) => typeof s === "string" && /^[\w-]{42}[AEIMQUYcgkosw048]$/.test(s);
export function chatProtocol(context: (...xs: string[]) => string, self: Contact, privateKey: CryptoKey, humanOnly = false) {
  let sequence = 0;
  const highest = new Map<string, number>();
  function canonical(row: unknown[]) {
    return utf8.encode(context("chat", JSON.stringify(row)));
  }
  async function create(body: string, options: Address) {
    check(!humanOnly || ((options.origin ?? "human") === "human" &&
      options.targetId === undefined && options.replyTo === undefined));
    const row = [self.id, ++sequence, Date.now(), body, options.origin ?? "human",
      options.targetId ?? null, options.replyTo ?? null];
    const sig = await crypto.subtle.sign(signature, privateKey, canonical(row));
    return JSON.stringify([...row, to64(new Uint8Array(sig))]);
  }
  async function read(text: string, members: Contact[], history: HostedState["messages"], expected?: string) {
    const row = unpack(text);
    check(Array.isArray(row) && row.length === 8);
    const [authorId, n, createdAt, body, origin, target, reply, sig] = row;
    check(!humanOnly || (origin === "human" && target === null && reply === null));
    const author = members.find(m => m.id === authorId);
    check(author && (expected ? authorId === expected : authorId !== self.id));
    check(Number.isSafeInteger(n) && n > 0 && Number.isSafeInteger(createdAt) && createdAt > 0);
    check(typeof body === "string" && bodyOk(body) && typeof sig === "string" && sig.length === 86);
    check(origin === "human" ? reply === null && (target === null || (identifier(target) && target !== authorId))
      : origin === "pigeon" && target === null && identifier(reply));
    const bytes = canonical(row.slice(0, -1));
    let valid = false;
    try { valid = await crypto.subtle.verify(signature, author.sign, from64(sig), bytes); } catch { /* reject */ }
    check(valid);
    if (n <= (highest.get(authorId) ?? 0)) return;
    highest.set(authorId, n);
    // Stale targets, delayed packets, new members missing the original request,
    // and racing duplicate replies should never wake anyone or kill the room.
    const now = Date.now();
    if (createdAt > now + 60_000 || now - createdAt > 900_000) return;
    if (target && !members.some(c => c.id === target)) return;
    if (reply) {
      const request = history.find(m => m.id === reply);
      if (!request || request.origin !== "human" || request.targetId !== authorId ||
          !request.createdAt || now - request.createdAt > 900_000 ||
          !members.some(c => c.id === request.authorId) || history.some(m => m.replyTo === reply)) return;
    }
    const id = to64(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)));
    const mine = authorId === self.id;
    return { id, authorId, body, createdAt, origin, targetId: target ?? undefined, replyTo: reply ?? undefined,
      sender: mine ? "You" : author.name, mine, delivered: !mine };
  }
  return { create, read };
}
