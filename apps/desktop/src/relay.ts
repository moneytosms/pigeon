// Device-owned rooms: the operator routes envelopes, never approves a member.
// All pairs include the owner. Guests cannot continue through a stale roster
// when the owner leaves; no guest has another guest's channel key.
import { identity, peerKeys, signature } from "./browser-identity.ts";
import { BadPacket, check, chatProtocol, nameOk, roster, type Contact } from "./relay-chat.ts";
import { bodyOk } from "./message.ts";
import { RelayRefusal, from64, open, randomKey, relayRequest, seal, to64, type Box, type Member } from "./room-api.ts";
import type { HostedState, HostedSession } from "./hosted.ts";

const utf8 = new TextEncoder();
const lease = 20_000;
const interval = 6_000;
const pendingTTL = 120_000;
const hostLease = 30_000;
const stamp = () => ({ tick: performance.now(), wall: Date.now() });
type Stamp = ReturnType<typeof stamp>;
const age = (s: Stamp) => Math.max(performance.now() - s.tick, Date.now() - s.wall);
type Peer = Member & {
  contact: Contact; rosterSent?: string; pin: string; incoming: string; outgoing: string; seen: number;
  // Only local approval, not a relay's "approved" field, sets this.
  granted: boolean; active: boolean; lastPulse?: Stamp;
};
const blank = (phase: HostedState["phase"]): HostedState => ({
  phase, pin: "", code: "", review: null, count: 0, messages: [], expires: null, sending: false,
});

export async function startRelay(
  role: "host" | "guest", code: string, notify: (s: HostedState) => void, relayOrigin: string, displayName?: string,
  hostHumanOnly = false,
): Promise<HostedSession> {
  const request = relayRequest(relayOrigin);
  const host = role === "host";
  check(typeof hostHumanOnly === "boolean");
  check(host ? code === "" : /^(?:relay02|human02)(?:\.[\w-]{43}){4}$/.test(code));
  // The invite selects a protocol, not a mutable guest preference. Distinct
  // domains bind the signed host grant, pair keys, packets and event signatures.
  // Rewriting just the prefix cannot upgrade a room or admit a mixed client.
  const humanOnly = host ? hostHumanOnly : code.startsWith("human02.");
  const domain = humanOnly ? "pigeon/relay/human/2" : "pigeon/relay/2";
  const [, target, invitation, expected, salt] = code.split(".");
  if (!host) for (const s of [target, invitation, expected, salt]) check(from64(s).length === 32);
  const local = await identity();
  const self = await peerKeys(local.key);
  const name = displayName?.trim().normalize("NFC") || (host ? "Host" : "Guest " + self.pin.slice(0, 10));
  check(nameOk(name));
  const me: Contact = { key: local.key, id: self.fingerprint, sign: self.sign, name };
  const started = stamp();
  const creds = host
    ? await request("create", { mode: "relay", key: local.key })
    : await request("join", { room: target, invite: invitation, key: local.key });
  const { room, member, token, expires } = creds;
  const owner = "owner" in creds ? creds.owner : member;
  const ownerKey = "ownerKey" in creds ? creds.ownerKey : local.key;
  const release = () => request(host ? "close" : "leave", {}, token).catch(() => {});
  const root = await (async () => {
    try {
      const root = await peerKeys(ownerKey);
      check(host || (room === target && owner !== member && root.fingerprint === expected));
      check(expires === 0);
      return root;
    } catch {
      await release();
      throw Error("Room setup failed");
    }
  })();
  let hostCheckIn = started;
  const context = (...xs: string[]) =>
    JSON.stringify([domain, relayOrigin, room, owner, expires, ...xs]);
  const chat = chatProtocol(context, me, local.sign, humanOnly);
  let directory: Contact[] = [me];
  const proof = (id: string, key: string) => utf8.encode(context("grant", id, key));
  let secret = host ? randomKey() : salt;
  const encode = (invite: string) => [humanOnly ? "human02" : "relay02", room, invite, root.fingerprint, secret].join(".");
  const state: HostedState = {
    ...blank("waiting"), humanOnly, pin: self.pin, code: "invite" in creds ? encode(creds.invite) : "",
    expires: null,
  };
  const controller = new AbortController();
  const { signal } = controller;
  const peers = new Map<string, Peer>();
  const seenIds = new Set<string>();
  let pending: Peer | undefined;
  let checked = host;
  let challenge: { nonce: string; issued: Stamp } | undefined;
  let fresh: Stamp | undefined;
  let invitationTime = started;
  let counter = 0, cursor = 0;
  let busy = false;
  let queue = Promise.resolve();
  let timer: ReturnType<typeof setTimeout>;
  const watchdog = setInterval(() => { if (!valid()) void stop("closed"); }, 500);
  function valid() {
    return !signal.aborted && (!host || age(hostCheckIn) < hostLease) &&
      (host || (fresh ? age(fresh) < lease : age(started) < pendingTTL)) &&
      (!challenge || age(challenge.issued) < lease);
  }
  function live() { check(valid()); }
  function active() { return [...peers.values()].filter(p => p.active); }
  function publish() {
    live();
    state.review = host ? pending?.member ?? null : checked ? null : owner;
    if (host) directory = [me, ...active().map(p => p.contact)];
    state.selfId = me.id;
    state.roomId = room;
    state.members = directory.map(({ id, name }) => ({ id, name }));
    state.count = directory.length;
    state.phase = state.review ? "verify" : active().length ? "open" : "waiting";
    notify({ ...state, messages: state.messages.map(m => ({ ...m })) });
  }
  async function stop(phase: "closed" | "blocked") {
    if (signal.aborted) return;
    clearTimeout(timer);
    clearInterval(watchdog);
    controller.abort();
    pending = undefined;
    peers.clear();
    secret = "";
    directory = [];
    Object.assign(state, blank(phase), { members: [], selfId: undefined });
    notify({ ...state });
    await release();
  }
  function serialize(work: () => Promise<void>) {
    const result = queue.then(async () => {
      live();
      await work();
      publish();
    });
    queue = result.catch(() => { if (!signal.aborted) void stop("blocked"); });
    return result;
  }
  function append(message: HostedState["messages"][number]) {
    live();
    state.messages = [...state.messages.slice(-39), message];
  }
  async function bind(m: Member): Promise<Peer> {
    const remote = await peerKeys(m.key);
    check(self.pin !== remote.pin);
    const bits = await crypto.subtle.deriveBits({ name: "ECDH", public: remote.dh }, local.dh, 256);
    const material = await crypto.subtle.importKey("raw", bits, "HKDF", false, ["deriveBits"]);
    async function derive(from: string, to: string) {
      const info = utf8.encode(context("envelope", from, to));
      const raw = await crypto.subtle.deriveBits(
        { name: "HKDF", hash: "SHA-256", salt: from64(secret), info }, material, 256,
      );
      return to64(new Uint8Array(raw));
    }
    return { ...m, contact: { key: m.key, name: "", id: remote.fingerprint, sign: remote.sign }, pin: remote.pin, incoming: await derive(m.member, member),
      outgoing: await derive(member, m.member), seen: 0, active: false, granted: false };
  }
  async function transmit(peer: Peer, kind: string, ...data: (string | number)[]) {
    live();
    check(peer.granted && (host || peer.member === owner));
    const text = JSON.stringify([++counter, kind, ...data]);
    const box = await seal(peer.outgoing, context("packet", member, peer.member), text);
    live();
    await request("send", { to: peer.member, box }, token, signal);
    live();
  }
  async function remove(id: string) {
    try {
      await request("remove", { member: id }, token, signal);
    } catch (err) {
      if (!(err instanceof RelayRefusal && err.status === 403)) throw err;
    }
    live();
    peers.delete(id);
  }
  // An individual guest can leave or stop polling during a host fan-out.
  // Drop that route on an explicit refusal. A transport error remains fatal.
  async function route(peer: Peer, kind: string, ...data: (string | number)[]) {
    try {
      await transmit(peer, kind, ...data);
      return true;
    } catch (error) {
      if (!(error instanceof RelayRefusal)) throw error;
      if (host) await remove(peer.member);
      else if (error.status !== 409) throw error;
      return false;
    }
  }
  async function pulse(peer: Peer) {
    challenge = { nonce: randomKey(), issued: stamp() };
    await transmit(peer, "challenge", challenge.nonce, name);
  }
  // Deliver the authenticated directory before forwarding a new member's
  // first message. Guests never rely on relay-supplied names or counts.
  function current() {
    return host ? [me, ...active().map(p => p.contact)] : directory;
  }
  function list() {
    return JSON.stringify(current().map(c => [c.key, c.name]));
  }
  async function syncRoster() {
    if (!host) return;
    const snapshot = list();
    for (const peer of active()) if (peer.rosterSent !== snapshot) {
      if (await route(peer, "members", snapshot)) peer.rosterSent = snapshot;
    }
  }
  async function receive(packet: Box) {
    const peer = peers.get(packet.from);
    if (!peer || packet.to !== member || (host && !peer.granted)) return;
    let row: unknown;
    try {
      row = JSON.parse(await open(peer.incoming, context("packet", peer.member, member), packet.box));
    } catch {
      throw new BadPacket("Invalid envelope");
    }
    live();
    check(Array.isArray(row) && (row.length === 3 || row.length === 4));
    const [n, kind, value, extra] = row;
    check(Number.isSafeInteger(n) && n > 0 && typeof value === "string");
    if (n <= peer.seen) return;
    peer.seen = n;
    if (kind === "grant") {
      check(!host && !peer.granted && row.length === 3 && value.length === 86);
      check(await crypto.subtle.verify(signature, root.sign, from64(value), proof(member, local.key)));
      live();
      peer.granted = true;
      await pulse(peer);
    } else if (kind === "challenge") {
      check(host && nameOk(extra) && /^[A-Za-z0-9_-]{42}[AEIMQUYcgkosw048]$/.test(value));
      check(!peer.active || peer.contact.name === extra);
      check(!active().some(p => p !== peer && p.contact.id === peer.contact.id));
      peer.contact.name = extra;
      peer.active = true;
      peer.lastPulse = stamp();
      const snapshot = list();
      if (await route(peer, "alive", value, snapshot)) peer.rosterSent = snapshot;
      await syncRoster();
    } else if (kind === "alive") {
      check(!host && challenge && challenge.nonce === value && peer.granted && typeof extra === "string");
      directory = await roster(extra, me, root.fingerprint, directory);
      // Measure from creation, NOT receipt. Delayed responses can't extend a lease.
      fresh = challenge.issued;
      challenge = undefined;
      peer.active = true;
    } else if (kind === "members") {
      check(!host && peer.active && row.length === 3);
      directory = await roster(value, me, root.fingerprint, directory);
    } else {
      check(kind === "chat" && peer.active && row.length === 3);
      const message = await chat.read(value, current(), state.messages, host ? peer.contact.id : undefined);
      if (!message) return;
      append(message);
      if (host) {
        for (const other of active()) if (other !== peer) await route(other, "chat", value);
      }
    }
  }
  async function rotate() {
    // The bounded anti-replay set allows 127 guest identities per room.
    // Stop advertising invitations when exhausted; existing chats stay live.
    if (seenIds.size >= 127) { state.code = ""; return; }
    const { invite } = await request("invite", {}, token, signal);
    live();
    secret = randomKey();
    state.code = encode(invite);
    invitationTime = stamp();
  }
  async function poll() {
    live();
    const sent = stamp();
    const p = await request("poll", { after: cursor }, token, signal);
    live();
    check(p.mode === "relay" && p.owner === owner && p.expires === expires);
    check(p.members.some(m => m.member === owner && m.status === "approved" && m.key === ownerKey));
    check(p.members.some(m => m.member === member && m.key === local.key && m.status === p.status));
    if (host || fresh) check(p.status === "approved");
    if (host) hostCheckIn = sent;
    for (const [id, peer] of peers) {
      if (!p.members.some(m => m.member === id)) {
        peers.delete(id);
        if (pending === peer) pending = undefined;
      }
    }
    for (const m of p.members) {
      if (m.member === member) continue;
      const prev = peers.get(m.member);
      if (prev) {
        check(prev.key === m.key && prev.status === m.status);
        // Give a new guest time to compare the host pin before the first
        // authenticated challenge. Only active guests need a short lease.
        if (host && prev.lastPulse && age(prev.lastPulse) >= (prev.active ? lease : pendingTTL)) {
          await remove(prev.member);
        }
        continue;
      }
      check(!seenIds.has(m.member) && seenIds.size < 128);
      seenIds.add(m.member);
      if (host) {
        check(!pending && m.status === "pending" && state.code);
        state.code = "";
        if (age(invitationTime) >= pendingTTL) {
          await remove(m.member);
          continue;
        }
      } else check(m.member === owner && m.key === ownerKey);
      try {
        const peer = await bind(m);
        live();
        peers.set(m.member, peer);
        if (host) pending = peer;
      } catch {
        live();
        check(host);
        await remove(m.member);
      }
    }
    if (host && !pending && (!state.code || age(invitationTime) >= pendingTTL)) await rotate();
    if (!checked || p.status === "pending") return;
    for (const packet of p.messages) {
      if (packet.seq <= cursor) continue;
      cursor = packet.seq;
      try {
        await receive(packet);
      } catch (error) {
        // Reject a corrupt guest in isolation, never collapse the whole room.
        live();
        if (!host || !(error instanceof BadPacket)) throw error;
        await remove(packet.from);
      }
    }
    await syncRoster();
    if (!host && fresh && !challenge && age(fresh) >= interval) {
      const peer = peers.get(owner);
      check(peer);
      await pulse(peer);
    }
  }
  function next() {
    if (signal.aborted) return;
    timer = setTimeout(() => { void serialize(poll).then(next, () => {}); }, 650);
  }
  await serialize(poll);
  next();

  function decide(allow: boolean) {
    const candidate = pending;
    check(host && candidate && !busy);
    busy = true;
    return serialize(async () => {
      // A poll already in flight may have retired this exact request.
      if (candidate !== pending || candidate.status !== "pending") return;
      if (allow) {
        const signed = await crypto.subtle.sign(signature, local.sign, proof(candidate.member, candidate.key));
        live();
        try {
          await request("approve", { member: candidate.member }, token, signal);
          candidate.status = "approved";
          candidate.granted = true;
          candidate.lastPulse = stamp();
          await route(candidate, "grant", to64(new Uint8Array(signed)));
        } catch (error) {
          if (!(error instanceof RelayRefusal && error.status === 403)) throw error;
          await remove(candidate.member);
        }
      } else {
        await remove(candidate.member);
      }
      pending = undefined;
      await rotate();
    }).finally(() => { busy = false; });
  }
  return {
    verify(pin) {
      live();
      if (host) {
        check(pending && pending.pin === pin);
        void decide(true).catch(() => {});
      } else {
        check(!checked && root.pin === pin);
        checked = true;
        publish();
      }
    },
    deny: () => decide(false),
    async send(body, options = {}) {
      live();
      check(!busy && state.phase === "open" && bodyOk(body));
      const { origin = "human", targetId, replyTo } = options;
      check(!humanOnly || (origin === "human" && targetId === undefined && replyTo === undefined));
      check(origin === "human" ? replyTo === undefined && (targetId === undefined || (targetId !== me.id &&
        current().some(c => c.id === targetId))) : origin === "pigeon" && targetId === undefined &&
        typeof replyTo === "string" && state.messages.some(m => m.id === replyTo && m.targetId === me.id));
      busy = true;
      state.sending = true;
      publish();
      try {
        let queued = false;
        await serialize(async () => {
          await poll();
          const text = await chat.create(body, { origin, targetId, replyTo });
          const message = await chat.read(text, current(), state.messages, me.id);
          if (!message) return;
          // For a targeted post the host must queue to the chosen device first.
          const destination = targetId ?? state.messages.find(m => m.id === replyTo)?.authorId;
          const routes = active().sort((a, b) =>
            Number(b.contact.id === destination) - Number(a.contact.id === destination));
          for (const peer of routes) {
            const accepted = await route(peer, "chat", text);
            if (!accepted && peer.contact.id === destination) return;
            if (accepted) queued = true;
          }
          if (queued) append(message);
        });
        // Missing recipients are not a session error. Keep the caller's draft.
        check(queued);
      } finally {
        busy = false;
        state.sending = false;
        if (valid()) publish();
      }
    },
    close: () => stop("closed"),
    end: () => stop("closed"),
  };
}
