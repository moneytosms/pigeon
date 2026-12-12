import test from "node:test";
import assert from "node:assert/strict";
import { identity, peerKeys } from "../src/browser-identity.ts";
import { chatProtocol, nameOk, roster } from "../src/relay-chat.ts";

async function participant(name, room = "one") {
  const local = await identity();
  const { fingerprint: id, sign } = await peerKeys(local.key);
  const contact = { key: local.key, name, id, sign };
  const protocol = chatProtocol((...xs) => JSON.stringify([room, ...xs]), contact, local.sign);
  return { contact, ...protocol };
}

test("names are labels, never authority", async () => {
  for (const invalid of ["", " bob", "a".repeat(33), "b\nob", "bob\u202e", "@Bob", "a\u200bb"])
    assert(!nameOk(invalid));
  for (const valid of ["അരുൺ", "Ajith 2", "A".repeat(32)]) assert(nameOk(valid));
  const a = await participant("Host");
  const b = await participant("Arjun");
  const rows = [a, b].map(({ contact: c }) => [c.key, c.name]);
  const read = r => roster(JSON.stringify(r), b.contact, a.contact.id, [a.contact, b.contact]);
  assert.deepEqual((await read(rows)).map(c => c.id), [a.contact.id, b.contact.id]);
  await assert.rejects(read(rows.toReversed()));
  await assert.rejects(read([...rows, rows[1]]));
  await assert.rejects(read([[a.contact.key, "Someone else"], rows[1]]));
});

test("host and peers verify room-bound signatures, author, target, message body, origin, freshness and replay", async () => {
  const [a, b, c] = await Promise.all(["A", "B", "C"].map(name => participant(name)));
  const members = [a.contact, b.contact, c.contact];
  const text = await a.create("Ready?", { targetId: b.contact.id });
  const read = packet => b.read(packet, members, [], a.contact.id);
  await assert.rejects(b.read(text, members, [], c.contact.id));
  const another = await participant("D", "two");
  await assert.rejects(another.read(text, members, []));
  for (const [slot, replacement] of [[0, c.contact.id], [1, 99], [2, 123], [3, "forged"],
    [4, "pigeon"], [5, c.contact.id], [6, b.contact.id], [7, "!".repeat(86)]]) {
    const changed = JSON.parse(text);
    changed[slot] = replacement;
    await assert.rejects(read(JSON.stringify(changed)));
  }
  assert.equal((await read(text)).body, "Ready?");
  assert.equal(await read(text), undefined);
  const now = Date.now;
  try {
    Date.now = () => now() + 900_001;
    assert.equal(await c.read(text, members, []), undefined);
  } finally { Date.now = now; }
});

test("people-only receivers reject validly signed tags and pigeon messages even from a modified sender", async () => {
  const local = await identity();
  const { fingerprint: id, sign } = await peerKeys(local.key);
  const self = { key: local.key, name: "Guest", id, sign };
  const host = await participant("Host");
  const restricted = chatProtocol((...xs) => JSON.stringify(["one", ...xs]), self, local.sign, true);
  const members = [host.contact, self];
  const text = await host.create("@Guest hello", {});
  assert.equal((await restricted.read(text, members, [])).body, "@Guest hello");
  for (const address of [{ targetId: id }, { origin: "pigeon", replyTo: id }]) {
    await assert.rejects(restricted.create("no", address));
    const signed = await host.create("no", address);
    await assert.rejects(restricted.read(signed, members, []));
  }
});
