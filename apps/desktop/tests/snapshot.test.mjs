import { test } from "node:test";
import assert from "node:assert/strict";
import { decodeSnapshot } from "../src/snapshot.ts";

const valid = { version: 1, channel: "general", expires: 105, messages: ["ആ 🕊", "</script>"] };
const encode = (obj) => Buffer.from(JSON.stringify(obj)).toString("base64");

test("accepts only bounded text and declines expired or malformed snapshots", () => {
  assert.deepEqual(decodeSnapshot(encode(valid), 100), valid);
  assert.equal(decodeSnapshot(encode(valid), 105), null);
  for (const value of [
    { channel: "unknown" },
    { version: 2 },
    { expires: 3701 },
    { messages: [{ html: "hello" }] },
    { messages: ["\0"] },
    { messages: ["🕊".repeat(8193)] },
    { messages: Array(51).fill("hi") },
    { messages: Array(9).fill("x".repeat(32768)) },
    { url: "not part of this contract" },
  ]) assert.equal(decodeSnapshot(encode({ ...valid, ...value }), 100), null);
  for (const value of [null, 4, "%", "x".repeat(2800001)]) {
    assert.equal(decodeSnapshot(value, 100), null);
  }
});
