import { bodyOk } from "./message.ts";
import { request, to64, randomKey, seal, open } from "./room-api.ts";
import {
  fingerprint,
  pinBytes,
  localDescription,
  checkRemote,
} from "./rtc-check.ts";

export type RtcState = {
  phase: "starting" | "waiting" | "verify" | "open" | "closed" | "blocked";
  pin: string;
  code: string;
  expires: number | null;
  sending: boolean;
  messages: { mine: boolean; body: string; delivered: boolean }[];
};
export type RtcSession = {
  verify(pin: string): void;
  send(body: string): void;
  close(): void;
};

export async function startRtc(
  role: "host" | "guest",
  code: string,
  onState: (s: RtcState) => void,
): Promise<RtcSession> {
  const host = role === "host";
  if (
    !window.isSecureContext ||
    (host ? code !== "" : !/^[\w-]{43}\.[\w-]{43}\.[\w-]{43}$/.test(code))
  )
    throw Error();
  const pc = new RTCPeerConnection({ iceServers: [], iceCandidatePoolSize: 0 });
  // A fixed negotiated channel avoids accepting unsolicited in-band channels.
  const dc = pc.createDataChannel("pigeon-direct-v1", {
    negotiated: true,
    id: 0,
    ordered: true,
  });
  const abort = new AbortController();
  const { signal } = abort;
  const start = performance.now();
  const wall = Date.now();
  const now = () => Math.max(Date.now(), wall + performance.now() - start);
  let deadline = wall + 1800000,
    lease = wall + 20000;
  let room = "",
    me = "",
    token = "",
    secret = "",
    other = "",
    expected = "",
    verified = "";
  let after = 0,
    approved = false,
    sent = false,
    received = false,
    ended = false;
  let incoming = 0,
    outgoing = 0,
    pendingUntil = Infinity;
  let tick: number | undefined;
  const state: RtcState = {
    phase: "starting",
    pin: "",
    code: "",
    expires: null,
    sending: false,
    messages: [],
  };
  const emit = () => onState({ ...state, messages: state.messages.slice() });
  function release() {
    if (token)
      void request(host ? "close" : "leave", {}, token).catch(() => {});
    token = secret = "";
  }
  function stop(phase: "closed" | "blocked" = "blocked") {
    if (ended) return;
    ended = true;
    window.clearInterval(clock);
    window.clearTimeout(tick);
    window.removeEventListener("pagehide", hide);
    abort.abort();
    dc.close();
    pc.close();
    release();
    Object.assign(state, {
      phase,
      messages: [],
      sending: false,
      code: "",
      pin: "",
      expires: null,
    });
    emit();
  }
  const hide = () => stop("closed");
  function check() {
    if (
      ended ||
      now() >=
        Math.min(
          lease,
          deadline,
          pendingUntil,
          state.phase === "open" ? Infinity : wall + 120000,
        )
    ) {
      stop();
      throw Error();
    }
  }
  const clock = window.setInterval(() => {
    try {
      check();
    } catch {
      /* expired */
    }
  }, 500);
  window.addEventListener("pagehide", hide);
  pc.ondatachannel = pc.ontrack = () => stop();
  pc.onconnectionstatechange = () => {
    if (["failed", "closed", "disconnected"].includes(pc.connectionState))
      stop();
  };
  dc.onclose = hide;
  dc.onerror = () => stop();
  function ready() {
    if (!ended && received && sent && verified && dc.readyState === "open") {
      check();
      state.phase = "open";
      state.code = "";
      emit();
    }
  }
  dc.onopen = () => {
    try {
      ready();
    } catch {
      stop();
    }
  };
  function append(mine: boolean, body: string) {
    state.messages.push({ mine, body, delivered: !mine });
    if (state.messages.length > 40) state.messages.shift();
    emit();
  }
  function write(s: string) {
    check();
    if (
      state.phase !== "open" ||
      dc.readyState !== "open" ||
      dc.bufferedAmount > 32768
    )
      throw Error();
    dc.send(s);
  }
  // Reliable ordered stream. At most one pending message per direction.
  // Receipt means accepted in this tab's RAM, never durable storage.
  dc.onmessage = ({ data }) => {
    try {
      check();
      if (
        state.phase !== "open" ||
        typeof data !== "string" ||
        data.length > 4120
      )
        throw Error();
      if (state.sending && data === "ack:" + outgoing) {
        const i = state.messages.findIndex((m) => m.mine && !m.delivered);
        if (i < 0) throw Error();
        state.messages[i] = { ...state.messages[i], delivered: true };
        state.sending = false;
        pendingUntil = Infinity;
        emit();
        return;
      }
      const prefix = "text:" + (incoming + 1) + ":";
      const body = data.slice(prefix.length);
      if (!data.startsWith(prefix) || !bodyOk(body)) throw Error();
      append(false, body);
      write("ack:" + ++incoming);
    } catch {
      stop();
    }
  };
  function aad(from: string, to: string, kind: string) {
    return ["pigeon/rtc/1", room, from, to, kind].join(":");
  }
  async function publish(desc: RTCSessionDescriptionInit) {
    check();
    await pc.setLocalDescription(desc);
    if (pc.iceGatheringState !== "complete")
      await new Promise<void>((resolve, reject) => {
        const timer = window.setTimeout(() => reject(Error()), 8000);
        pc.onicegatheringstatechange = () => {
          if (pc.iceGatheringState === "complete") {
            window.clearTimeout(timer);
            resolve();
          }
        };
      });
    check();
    const sdp = localDescription(pc.localDescription!.sdp);
    if (fingerprint(sdp) !== state.pin) throw Error();
    const box = await seal(secret, aad(me, other, desc.type), sdp);
    check();
    sent = true;
    await request("send", { to: other, box }, token, signal);
    check();
    ready();
  }
  async function poll() {
    check();
    const t = now();
    const p = await request("poll", { after }, token, signal);
    check();
    if (
      p.mode !== "host" ||
      p.owner !== (host ? me : other) ||
      p.expires !== deadline
    )
      throw Error();
    const self = p.members.find((m) => m.member === me);
    if (
      !self ||
      self.key !== to64(pinBytes(state.pin)) ||
      self.status !== p.status ||
      p.members.length > 2 ||
      (host && p.status !== "approved")
    )
      throw Error();
    lease = t + 20000;
    const peer = p.members.find((m) =>
      host ? m.member !== me : m.member === other,
    );
    if (!peer) {
      if (other || p.messages.length) throw Error();
    } else {
      if (!other) {
        other = peer.member;
        expected = peer.key;
        state.phase = "verify";
        emit();
      }
      if (
        (!host && peer.status !== "approved") ||
        peer.member !== other ||
        peer.key !== expected ||
        other === me ||
        expected === to64(pinBytes(state.pin))
      )
        throw Error();
      if (verified) {
        if (host && !approved) {
          if (peer.status !== "pending") throw Error();
          await request("approve", { member: other }, token, signal);
          check();
          approved = true;
          await publish(await pc.createOffer());
        } else if (
          (host && peer.status !== "approved") ||
          (!host && p.status !== "approved" && (received || p.messages.length))
        )
          throw Error();
        for (const msg of p.messages) {
          if (
            received ||
            msg.from !== other ||
            msg.to !== me ||
            msg.seq <= after
          )
            throw Error();
          const type = host ? "answer" : "offer";
          const sdp = await open(secret, aad(other, me, type), msg.box);
          check();
          checkRemote(sdp, verified);
          await pc.setRemoteDescription({ type, sdp });
          check();
          if (fingerprint(pc.remoteDescription!.sdp) !== verified)
            throw Error();
          after = msg.seq;
          received = true;
          if (!host) await publish(await pc.createAnswer());
          ready();
        }
      }
    }
    if (!ended)
      tick = window.setTimeout(
        () => void poll().catch(() => stop()),
        state.phase === "open" ? 2000 : 850,
      );
  }
  async function init() {
    // Derive the public pin without starting ICE or sending any network hints.
    state.pin = fingerprint((await pc.createOffer()).sdp!);
    const key = to64(pinBytes(state.pin));
    check();
    const [id, invite, shared] = code.split(".");
    const info = host
      ? await request("create", { mode: "host", key })
      : await request("join", { room: id, invite, key });
    token = info.token;
    if (ended) {
      release();
      return;
    }
    check();
    room = info.room;
    me = info.member;
    deadline = info.expires;
    if (deadline > wall + 1810000) throw Error();
    check();
    state.expires = Math.floor(deadline / 1000);
    if ("invite" in info) {
      secret = randomKey();
      state.code = [room, info.invite, secret].join(".");
      state.phase = "waiting";
    } else {
      if (info.mode !== "host" || info.room !== id) throw Error();
      secret = shared;
      other = info.owner;
      expected = info.ownerKey;
      state.phase = "verify";
    }
    emit();
    await poll();
  }
  void init().catch(() => stop());
  return {
    verify(pin) {
      check();
      if (state.phase !== "verify") throw Error();
      try {
        if (to64(pinBytes(pin)) !== expected || pin === state.pin)
          throw Error();
        verified = pin;
        state.phase = "waiting";
        state.code = "";
        emit();
      } catch {
        stop();
        throw Error();
      }
    },
    send(body) {
      check();
      if (!bodyOk(body) || state.sending || state.phase !== "open")
        throw Error();
      try {
        write("text:" + ++outgoing + ":" + body);
        pendingUntil = now() + 15000;
        state.sending = true;
        append(true, body);
      } catch {
        stop();
        throw Error();
      }
    },
    close: hide,
  };
}
