// Ephemeral server rooms. The service relays per-recipient ciphertext; it
// cannot certify a guest. A different program served from this origin could
// still read the room. See docs for the limits of this experiment.
import { from64, open, randomKey, request, seal, to64, type Box, type Member } from "./room-api.ts";
import { bodyOk } from "./message.ts";

type Phase = "starting" | "waiting" | "verify" | "open" | "closed" | "blocked";
type Message = { mine: boolean; body: string; delivered: boolean; sender: string };
export type HostedState = {
  phase: Phase;
  pin: string;
  code: string;
  review: string | null;
  count: number;
  messages: Message[];
  expires: number | null;
  sending: boolean;
};
export type HostedSession = {
  verify(pin: string): void;
  deny(): Promise<void>;
  send(body: string): Promise<void>;
  close(): Promise<void>;
  end(): Promise<void>;
};

const utf8 = new TextEncoder();
const ecdh = { name: "ECDH", namedCurve: "P-256" };
const signing = { name: "ECDSA", namedCurve: "P-256" };
const signature = { name: "ECDSA", hash: "SHA-256" };
const domain = "pigeon/server/1";
const canonical = (...xs: (number | string)[]) => JSON.stringify([domain, ...xs]);
function ensure(value: unknown): asserts value {
  if (!value) throw Error("Room verification failed");
}

async function identity() {
  const dh = await crypto.subtle.generateKey(ecdh, false, ["deriveBits"]);
  const sign = await crypto.subtle.generateKey(signing, false, ["sign", "verify"]);
  const publicBytes = new Uint8Array(130);
  publicBytes.set(new Uint8Array(await crypto.subtle.exportKey("raw", dh.publicKey)));
  publicBytes.set(new Uint8Array(await crypto.subtle.exportKey("raw", sign.publicKey)), 65);
  return { key: to64(publicBytes), dh: dh.privateKey, sign: sign.privateKey };
}
async function peerKeys(key: string) {
  const bytes = from64(key);
  ensure(bytes.length === 130);
  const dh = await crypto.subtle.importKey("raw", bytes.slice(0, 65), ecdh, false, []);
  const sign = await crypto.subtle.importKey("raw", bytes.slice(65), signing, false, ["verify"]);
  const fingerprint = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  const pin = Array.from(fingerprint, b => b.toString(16).padStart(2, "0")).join("");
  return { dh, sign, pin, fingerprint: to64(fingerprint) };
}

type Peer = Member & { pin: string; incoming: string; outgoing: string };
type Kind = "grant" | "hello" | "ready" | "chat";
const empty = (phase: Phase): HostedState => ({
  phase, pin: "", code: "", review: null, count: 0, messages: [], expires: null, sending: false,
});

export async function startHosted(
  role: "host" | "guest", code: string, notify: (s: HostedState) => void,
): Promise<HostedSession> {
  const host = role === "host";
  ensure(host ? code === "" : /^pigeon1(?:\.[a-zA-Z0-9_-]{43}){4}$/.test(code));
  const [, target, invitation, expected, salt] = code.split(".");
  if (!host) for (const s of [target, invitation, expected, salt]) ensure(from64(s).length === 32);
  const local = await identity();
  const { key } = local;
  const self = await peerKeys(key);
  const creds = host
    ? await request("create", { mode: "server", key })
    : await request("join", { room: target, invite: invitation, key });
  const { room, member, token, expires } = creds;
  const owner = "owner" in creds ? creds.owner : member;
  const ownerKey = "ownerKey" in creds ? creds.ownerKey : key;
  const remaining = expires - Date.now();
  const root = await (async () => {
    try {
      const root = await peerKeys(ownerKey);
      if ("mode" in creds) {
        ensure(room === target && creds.mode === "server" && owner !== member && root.fingerprint === expected);
      }
      ensure(remaining > 0 && remaining <= 1_800_000);
      return root;
    } catch {
      await request(host ? "close" : "leave", {}, token).catch(() => {});
      throw Error("Room setup failed");
    }
  })();
  const deadline = performance.now() + remaining;
  const secret = host ? randomKey() : salt;
  const encode = (invite: string) => ["pigeon1", room, invite, root.fingerprint, secret].join(".");
  const state: HostedState = {
    ...empty("waiting"), pin: self.pin, code: "invite" in creds ? encode(creds.invite) : "",
    expires: Math.floor(expires / 1000),
  };
  const controller = new AbortController();
  const { signal } = controller;
  const peers = new Map<string, Peer>();
  const approved = new Set<string>();
  // Persist sequence high-water marks even when a member disappears from
  // a poll. Fail closed on churn rather than evicting the replay boundary.
  const seen = new Map<string, number>();
  let guest: Peer | undefined;
  let trusted = host;
  let certificate = "";
  let cursor = 0, counter = 0;
  let inviteTime = performance.now();
  let timer: ReturnType<typeof setTimeout>;
  let queue = Promise.resolve();
  let busy = false;
  let stopped = false;

  function live() {
    ensure(!stopped && Date.now() < expires && performance.now() < deadline);
  }
  function publish() {
    live();
    state.review = host ? guest?.member ?? null : trusted ? null : owner;
    state.count = (host || certificate ? 1 : 0) + approved.size;
    state.phase = state.review ? "verify" : approved.size ? "open" : "waiting";
    notify({ ...state, messages: [...state.messages] });
  }
  function append(m: Message) {
    state.messages = [...state.messages.slice(-39), m];
  }
  const expiryTimer = setTimeout(() => void stop("closed"), remaining);
  const guestTimer = host ? undefined : setTimeout(() => {
    if (!certificate) void stop("blocked");
  }, 120_000);
  async function stop(phase: "closed" | "blocked", end = false) {
    if (stopped) return;
    stopped = true;
    clearTimeout(timer);
    clearTimeout(expiryTimer);
    clearTimeout(guestTimer);
    controller.abort();
    peers.clear();
    approved.clear();
    guest = undefined;
    certificate = "";
    Object.assign(state, empty(phase));
    notify({ ...state });
    await request(end && host ? "close" : "leave", {}, token).catch(() => {});
  }
  function serialize(work: () => Promise<void>) {
    const result = queue.then(async () => {
      live();
      await work();
      if (!stopped) publish();
    });
    queue = result.catch(() => { if (!stopped) void stop("blocked"); });
    return result;
  }
  function proof(id: string, publicKey: string) {
    return utf8.encode(canonical("approved", room, owner, expires, id, publicKey));
  }
  async function bind(m: Member): Promise<Peer> {
    const remote = await peerKeys(m.key);
    ensure(remote.pin !== self.pin && (m.member !== owner || m.key === ownerKey));
    const bits = await crypto.subtle.deriveBits({ name: "ECDH", public: remote.dh }, local.dh, 256);
    const material = await crypto.subtle.importKey("raw", bits, "HKDF", false, ["deriveBits"]);
    async function derive(from: string, to: string) {
      const info = utf8.encode(canonical("envelope", room, owner, expires, from, to));
      const raw = await crypto.subtle.deriveBits(
        { name: "HKDF", hash: "SHA-256", salt: from64(secret), info }, material, 256,
      );
      return to64(new Uint8Array(raw));
    }
    return { ...m, pin: remote.pin, incoming: await derive(m.member, member), outgoing: await derive(member, m.member) };
  }
  const aad = (from: string, to: string) => canonical("message", room, owner, expires, from, to);
  async function transmit(peer: Peer, kind: Kind, body = "") {
    live();
    const text = JSON.stringify([++counter, kind, certificate, body]);
    const box = await seal(peer.outgoing, aad(member, peer.member), text);
    live();
    await request("send", { to: peer.member, box }, token, signal);
  }
  async function receive(packet: Box) {
    const peer = peers.get(packet.from);
    if (!peer || peer.status !== "approved" || packet.to !== member) return;
    const text = await open(peer.incoming, aad(peer.member, member), packet.box);
    const row: unknown = JSON.parse(text);
    ensure(Array.isArray(row) && row.length === 4);
    const [n, kind, auth, body] = row;
    ensure(Number.isSafeInteger(n) && n > 0 && typeof auth === "string" && typeof body === "string");
    if (n <= (seen.get(peer.member) ?? 0)) return;
    if (peer.member !== owner) {
      ensure(auth.length === 86 && await crypto.subtle.verify(signature, root.sign, from64(auth), proof(peer.member, peer.key)));
    }
    live();
    seen.set(peer.member, n);
    if (kind === "grant") {
      ensure(!host && !certificate && peer.member === owner && body.length === 86);
      ensure(await crypto.subtle.verify(signature, root.sign, from64(body), proof(member, key)));
      clearTimeout(guestTimer);
      certificate = body;
      approved.add(owner);
      for (const other of peers.values()) {
        if (other.status === "approved") await transmit(other, "hello");
      }
    } else if (kind === "hello" || kind === "ready") {
      ensure(host || certificate);
      approved.add(peer.member);
      if (kind === "hello") await transmit(peer, "ready");
    } else {
      ensure(kind === "chat" && approved.has(peer.member) && bodyOk(body));
      append({ body, sender: peer.member === owner ? "Host" : "Guest " + peer.pin.slice(0, 10), delivered: true, mine: false });
    }
  }
  async function poll() {
    const p = await request("poll", { after: cursor }, token, signal);
    live();
    ensure(p.mode === "server" && p.owner === owner && p.expires === expires);
    ensure(p.members.some(m => m.member === member && m.key === key && m.status === p.status));
    if (host || certificate) ensure(p.status === "approved");
    else ensure(p.members.some(m => m.member === owner && m.status === "approved" && m.key === ownerKey));
    for (const id of peers.keys()) {
      if (!p.members.some(m => m.member === id)) {
        peers.delete(id);
        approved.delete(id);
      }
    }
    for (const m of p.members) {
      if (m.member === member) continue;
      const prev = peers.get(m.member);
      if (prev) {
        ensure(m.key === prev.key && (prev.status === "pending" || m.status === "approved"));
        prev.status = m.status;
      } else {
        if (m.member === owner && seen.has(owner)) {
          // The original owner may renew a suspended tab. Its key is
          // pinned, and its replay boundary must survive the absence.
          ensure(m.key === ownerKey);
          if (certificate) approved.add(owner);
        } else {
          ensure(!seen.has(m.member) && seen.size < 128);
          seen.set(m.member, 0);
        }
        try {
          peers.set(m.member, await bind(m));
        } catch {
          // A malformed join must not tear down the owner's existing room.
          ensure(host && m.status === "pending");
          await request("remove", {member:m.member}, token, signal);
          inviteTime = -Infinity;
        }
      }
    }
    if (host) {
      const pending = [...peers.values()].find(m => m.status === "pending");
      if ((pending && guest !== pending) || performance.now() - inviteTime > 115_000) {
        state.code = encode((await request("invite", {}, token, signal)).invite);
        inviteTime = performance.now();
      }
      guest = pending;
    }
    if (!trusted || p.status === "pending") return;
    for (const packet of p.messages) {
      if (packet.seq <= cursor) continue;
      cursor = packet.seq;
      await receive(packet);
    }
  }
  function next() {
    if (stopped) return;
    timer = setTimeout(() => { void serialize(poll).then(next, () => {}); }, 650);
  }
  await serialize(poll);
  next();

  function decide(allow: boolean) {
    const candidate = guest;
    ensure(host && candidate && !busy);
    busy = true;
    return serialize(async () => {
      ensure(candidate === guest && candidate.status === "pending");
      if (allow) {
        const signed = await crypto.subtle.sign(signature, local.sign, proof(candidate.member, candidate.key));
        await request("approve", { member: candidate.member }, token, signal);
        candidate.status = "approved";
        await transmit(candidate, "grant", to64(new Uint8Array(signed)));
      } else {
        await request("remove", { member: candidate.member }, token, signal);
      }
      guest = undefined;
    }).finally(() => { busy = false; });
  }

  return {
    verify(pin) {
      live();
      if (host) {
        ensure(guest && guest.pin === pin);
        void decide(true).catch(() => {});
      } else {
        ensure(!trusted && root.pin === pin);
        trusted = true;
        publish();
      }
    },
    deny: () => decide(false),
    async send(body) {
      live();
      ensure(!busy && state.phase === "open" && bodyOk(body));
      busy = true;
      state.sending = true;
      publish();
      try {
        let sent = false;
        await serialize(async () => {
          // The owner can leave between the prior poll and this send.
          // Reconcile participants before encrypting any chat text.
          await poll();
          if (!approved.size || guest) return;
          for (const id of approved) {
            const peer = peers.get(id);
            ensure(peer);
            await transmit(peer, "chat", body);
          }
          live();
          append({ mine: true, delivered: true, sender: "You", body });
          sent = true;
        });
        ensure(sent);
      } finally {
        busy = false;
        state.sending = false;
        if (!stopped) publish();
      }
    },
    close: () => stop("closed"),
    end: () => stop("closed", true),
  };
}
