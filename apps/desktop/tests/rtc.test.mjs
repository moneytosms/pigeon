import { test } from "node:test";
import assert from "node:assert/strict";
import {
  fingerprint,
  localDescription,
  checkRemote,
  pinBytes,
} from "../src/rtc-check.ts";
import { startRtc } from "../src/rtc.ts";
import { randomKey, to64 } from "../src/room-api.ts";

const fp = "ab".repeat(32);
const candidate =
  "a=candidate:100 1 udp 2122260223 192.168.10.5 51005 typ host generation 0 network-cost 10";
function description(pin) {
  return [
    "v=0",
    "m=application 9 UDP/DTLS/SCTP webrtc-datachannel",
    "c=IN IP4 0.0.0.0",
    candidate,
    "a=fingerprint:sha-256 " + pin.match(/../g).join(":"),
    "a=sctp-port:5000",
    "",
  ].join("\r\n");
}
test("RTC requires exactly one application section and the separately verified SHA-256 pin", () => {
  const s = description(fp);
  assert.equal(fingerprint(s), fp);
  assert.doesNotThrow(() => checkRemote(s, fp));
  assert.throws(() => checkRemote(s, "00".repeat(32)));
  for (const invalid of [
    s + s,
    s.replace("application", "video"),
    s.replace("sha-256", "sha-1"),
    s.replace("ab:", ""),
    s.replaceAll("\r\n", "\n"),
    s.replace(candidate, "a=fingerprint:sha-256 00"),
    s + "a=" + "x".repeat(17000),
  ])
    assert.throws(() => checkRemote(invalid, fp));
});
test("RTC restricts signaled routes and fails closed with no usable host candidate", () => {
  const s = description(fp);
  for (const host of [
    "127.0.0.1",
    "10.9.8.7",
    "172.31.2.3",
    "a9999999-aaaa-bbbb-cccc-012345678901.local",
  ]) {
    assert.doesNotThrow(() => checkRemote(s.replace("192.168.10.5", host), fp));
  }
  for (const bad of [
    "203.0.113.20",
    "not-a-host.local",
    "10.9.256.7",
    "0177.0.0.1",
    "172.32.0.1",
    "0.0.0.0",
  ]) {
    const raw = s.replace("192.168.10.5", bad);
    assert.throws(() => checkRemote(raw, fp));
    assert.ok(!localDescription(raw).includes(bad) || bad === "0.0.0.0");
    assert.throws(() => checkRemote(localDescription(raw), fp));
  }
  for (const invalid of [
    s.replace("typ host", "typ relay"),
    s.replace("udp", "tcp"),
    s.replace("51005", "65536"),
    s.replace(candidate, Array(33).fill(candidate).join("\r\n")),
  ])
    assert.throws(() => checkRemote(invalid, fp));
});

// Deterministic in-memory data channel and signaling stubs, not a WebRTC trial.
// Exercise the actual pin checks, AES-GCM envelope, polling and receipt paths.
test("no chat through signaling, no offer before approval, no ACK before a tab accepts", async (t) => {
  const peers = [],
    members = [],
    packets = [],
    expires = Date.now() + 1800000;
  const room = randomKey(),
    invite = randomKey();
  const ids = [randomKey(), randomKey()],
    tokens = [randomKey(), randomKey()];
  const payloads = [];
  class Peer {
    iceGatheringState = "complete";
    pin = (peers.length ? "cd" : "ab").repeat(32);
    constructor(config) {
      assert.deepEqual(config.iceServers, []);
      peers.push(this);
    }
    createDataChannel(label, options) {
      assert.ok(options.negotiated);
      return (this.ch = {
        readyState: "connecting",
        bufferedAmount: 0,
        close() {},
        send: (data) => {
          const other = peers.find((p) => p !== this);
          queueMicrotask(() => other.ch.onmessage({ data }));
        },
      });
    }
    async createOffer() {
      return { type: "offer", sdp: description(this.pin) };
    }
    async createAnswer() {
      return { type: "answer", sdp: description(this.pin) };
    }
    async setLocalDescription(d) {
      this.localDescription = d;
    }
    async setRemoteDescription(d) {
      this.remoteDescription = d;
      if (d.type === "answer")
        setImmediate(() =>
          peers.forEach((p) => {
            p.ch.readyState = "open";
            p.ch.onopen();
          }),
        );
    }
    close() {}
  }
  const globals = {
    window: {
      isSecureContext: true,
      addEventListener() {},
      removeEventListener() {},
      setTimeout,
      clearTimeout,
      setInterval,
      clearInterval,
    },
    location: { origin: "http://127.0.0.1:4317" },
    RTCPeerConnection: Peer,
    fetch: async (path, opts) => {
      const body = JSON.parse(opts.body);
      payloads.push(opts.body);
      const i = tokens.indexOf(opts.headers.Authorization?.slice(7));
      if (path === "/api/create" || path === "/api/join") {
        const n = members.length;
        members.push({
          member: ids[n],
          key: body.key,
          status: n ? "pending" : "approved",
        });
        return Response.json({
          room,
          member: ids[n],
          token: tokens[n],
          expires,
          ...(n
            ? { mode: "host", owner: ids[0], ownerKey: members[0].key }
            : { invite }),
        });
      }
      if (path === "/api/poll")
        return Response.json({
          mode: "host",
          owner: ids[0],
          expires,
          status: members[i].status,
          members,
          messages: packets.filter(
            (m) => m.to === ids[i] && m.seq > body.after,
          ),
        });
      if (path === "/api/approve") members[1].status = "approved";
      if (path === "/api/send") {
        packets.push({ ...body, seq: packets.length + 1, from: ids[i] });
        return Response.json({ seq: packets.length });
      }
      return Response.json({ ok: true });
    },
  };
  const sessions = [];
  t.after(() => sessions.forEach((s) => s.close()));
  for (const [name, value] of Object.entries(globals)) {
    const prev = Object.getOwnPropertyDescriptor(globalThis, name);
    Object.defineProperty(globalThis, name, { configurable: true, value });
    t.after(() => {
      if (prev) Object.defineProperty(globalThis, name, prev);
      else delete globalThis[name];
    });
  }
  const wait = async (pred) => {
    for (let i = 0; i < 120; i++) {
      if (pred()) return;
      await new Promise((r) => setTimeout(r, 50));
    }
    assert.fail("fixture stalled");
  };
  let a, b;
  const host = await startRtc("host", "", (s) => (a = s));
  sessions.push(host);
  await wait(() => a?.code);
  const secret = a.code.split(".")[2];
  const guest = await startRtc("guest", a.code, (s) => (b = s));
  sessions.push(guest);
  await wait(() => a?.phase === "verify" && b?.phase === "verify");
  assert.equal(members[0].key, to64(pinBytes(a.pin)));
  assert.equal(packets.length, 0);
  assert.throws(() => guest.send("too early"));
  host.verify(b.pin);
  await wait(() => packets.length === 1);
  assert.equal(peers[1].remoteDescription, undefined);
  guest.verify(a.pin);
  await wait(() => a.phase === "open" && b.phase === "open");
  assert.throws(() => host.send("€".repeat(1366)));
  host.send("synthetic chat 🐦");
  assert.equal(a.messages[0].delivered, false);
  await wait(() => a.messages[0].delivered);
  assert.equal(b.messages[0].body, "synthetic chat 🐦");
  guest.send("synthetic reply");
  await wait(() => b.messages[1].delivered);
  assert.equal(a.messages[1].body, "synthetic reply");
  assert.equal(packets.length, 2);
  assert.ok(
    payloads.every(
      (s) =>
        !s.includes(secret) &&
        !s.includes("synthetic") &&
        !s.includes("fingerprint"),
    ),
  );
  peers[0].ch.onmessage({ data: "text:1:duplicate" });
  assert.equal(a.phase, "blocked");
  assert.equal(a.messages.length, 0);
});
