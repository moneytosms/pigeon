import assert from "node:assert/strict";
import { test } from "node:test";
import { receiptText, requestState, visibleRows } from "../src/request-state.ts";

const question = {
  id: "ask", room: "room", author: "alice", name: "Alice", text: "Which test?",
  target: "bob", kind: "human", mine: true, delivered: true, at: 100,
};
const receipt = {
  ...question, id: "receipt", author: "bob", name: "Bob", target: undefined,
  reply_to: "ask", kind: "ask_status", mine: false, text: "declined",
};

test("only my structured questions show queue, delivery and expiry status", () => {
  assert.equal(requestState(question, [], 999), "Checking…");
  assert.equal(requestState({ ...question, delivered: false }, [], 999), "Queued");
  assert.equal(requestState(question, [], 1000), "No reply yet");
  assert.equal(requestState({ ...question, target: undefined }, [receipt], 999), undefined);
  assert.equal(requestState({ ...question, mine: false }, [receipt], 999), undefined);
});

test("only a correlated response resolves a question, even after expiry", () => {
  const answer = { ...receipt, kind: "pigeon", text: "The unit test" };
  assert.equal(requestState(question, [answer], 1500), "Answered");
  const inPerson = { ...receipt, kind: "human", text: "It's the unit test" };
  assert.equal(requestState(question, [inPerson], 1500), "Answered");
  assert.deepEqual(visibleRows([question, inPerson]), [question, inPerson]);
  assert.equal(requestState(question, [receipt], 1500), "Teammate declined");
  assert.equal(requestState(question, [{ ...receipt, text: "failed" }], 1500), "Pigeon couldn’t answer");
  for (const invalid of [
    { ...receipt, room: "other" }, { ...receipt, author: "charlie" },
    { ...receipt, reply_to: "other" }, { ...receipt, kind: "pigeon", author: "charlie" },
    { ...receipt, kind: "human", author: "charlie" },
    { ...receipt, text: "unknown" },
  ]) assert.equal(requestState(question, [invalid], 999), "Checking…");
});

test("correlated receipts aren't chat bubbles; known orphan receipts stay readable", () => {
  assert.deepEqual(visibleRows([question, receipt]), [question]);
  assert.deepEqual(visibleRows([receipt]), [receipt]);
  assert.equal(receiptText(receipt), "Teammate declined");
  assert.deepEqual(visibleRows([{ ...receipt, text: "unknown" }]), []);
});
