import assert from "node:assert/strict";
import test from "node:test";
import {
  excerpt,
  highlight,
  isFindShortcut,
  queryTerms,
} from "../src/search.ts";

test("query terms mirror what the daemon accepts", () => {
  assert.deepEqual(queryTerms("  Lunch  FRIDAY "), ["lunch", "friday"]);
  assert.equal(queryTerms(""), null);
  assert.equal(queryTerms("   "), null);
  assert.equal(queryTerms("x".repeat(201)), null);
  assert.equal(queryTerms("a b c d e f g h i"), null);
  assert.equal(queryTerms("bell\u0007"), null);
  assert.deepEqual(queryTerms("x".repeat(200)), ["x".repeat(200)]);
});

test("highlight marks every match without touching the text", () => {
  const parts = highlight("Friday lunch, then friday drinks", ["friday", "lunch"]);
  assert.equal(parts.map((p) => p.text).join(""), "Friday lunch, then friday drinks");
  assert.deepEqual(
    parts.filter((p) => p.hit).map((p) => p.text),
    ["Friday", "lunch", "friday"],
  );
  assert.deepEqual(highlight("nothing here", ["zzz"]), [
    { text: "nothing here", hit: false },
  ]);
  // A wildcard-looking term is literal text, never a pattern.
  assert.deepEqual(
    highlight("50% off", ["50%"]).filter((p) => p.hit).map((p) => p.text),
    ["50%"],
  );
});

test("excerpt keeps the first match in view", () => {
  const text = "a".repeat(500) + " needle " + "b".repeat(500);
  const cut = excerpt(text, ["needle"]);
  assert.ok(cut.includes("needle"));
  assert.ok(cut.startsWith("…") && cut.endsWith("…"));
  assert.equal(excerpt("short", ["x"]), "short");
});

test("find shortcut is Ctrl+F or Cmd+F only", () => {
  const key = (o) => ({ key: "f", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...o });
  assert.ok(isFindShortcut(key({ ctrlKey: true })));
  assert.ok(isFindShortcut(key({ metaKey: true, key: "F" })));
  assert.ok(!isFindShortcut(key({})));
  assert.ok(!isFindShortcut(key({ ctrlKey: true, shiftKey: true })));
  assert.ok(!isFindShortcut(key({ ctrlKey: true, metaKey: true })));
});
