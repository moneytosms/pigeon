import assert from "node:assert/strict";
import { test } from "node:test";
import { shortcutFor, stepRoom, SHORTCUTS } from "../src/shortcuts.ts";

const key = (key, extra = {}) => ({
  key,
  code: "",
  altKey: false,
  ctrlKey: false,
  metaKey: false,
  shiftKey: false,
  target: { tagName: "BODY" },
  ...extra,
});
const textarea = { tagName: "TEXTAREA" };

test("Alt+arrows move between rooms, even from the composer", () => {
  assert.equal(shortcutFor(key("ArrowDown", { altKey: true })), "next-room");
  assert.equal(shortcutFor(key("ArrowUp", { altKey: true })), "previous-room");
  assert.equal(
    shortcutFor(key("ArrowDown", { altKey: true, target: textarea })),
    "next-room",
  );
  assert.equal(
    shortcutFor(key("ArrowDown", { altKey: true, target: { tagName: "SELECT" } })),
    undefined,
  );
  assert.equal(shortcutFor(key("ArrowDown")), undefined);
});

test("Alt+letters open sheets by physical key", () => {
  assert.equal(shortcutFor(key("r", { altKey: true, code: "KeyR" })), "requests");
  assert.equal(shortcutFor(key("®", { altKey: true, code: "KeyR" })), "requests");
  assert.equal(shortcutFor(key("n", { altKey: true, code: "KeyN" })), "new-room");
  assert.equal(shortcutFor(key("j", { altKey: true, code: "KeyJ" })), "join-room");
  assert.equal(shortcutFor(key("x", { altKey: true, code: "KeyX" })), undefined);
  // Option+N types a character on a Mac, so leave it alone in a text field.
  assert.equal(
    shortcutFor(key("Dead", { altKey: true, code: "KeyN", target: textarea })),
    undefined,
  );
  assert.equal(
    shortcutFor(key("n", { altKey: true, code: "KeyN", target: textarea })),
    "new-room",
  );
});

test("/ focuses the composer, but not while typing", () => {
  assert.equal(shortcutFor(key("/")), "focus-composer");
  assert.equal(shortcutFor(key("/", { target: textarea })), undefined);
  assert.equal(shortcutFor(key("/", { target: { tagName: "input" } })), undefined);
  assert.equal(
    shortcutFor(key("/", { target: { tagName: "DIV", isContentEditable: true } })),
    undefined,
  );
});

test("? and F1 open Help unless a dialog is open or a field has focus", () => {
  assert.equal(shortcutFor(key("?", { shiftKey: true })), "help");
  assert.equal(shortcutFor(key("F1")), "help");
  assert.equal(shortcutFor(key("?", { shiftKey: true }), { dialogOpen: true }), undefined);
  assert.equal(shortcutFor(key("F1"), { dialogOpen: true }), undefined);
  assert.equal(shortcutFor(key("?", { target: { tagName: "SELECT" } })), undefined);
  assert.equal(
    shortcutFor(key("ArrowDown", { altKey: true }), { dialogOpen: true }),
    undefined,
  );
});

test("Ctrl, Meta, Alt+Shift, IME and handled keys are ignored", () => {
  assert.equal(shortcutFor(key("ArrowDown", { altKey: true, ctrlKey: true })), undefined);
  assert.equal(shortcutFor(key("r", { altKey: true, ctrlKey: true, code: "KeyR" })), undefined);
  assert.equal(shortcutFor(key("j", { altKey: true, metaKey: true, code: "KeyJ" })), undefined);
  assert.equal(shortcutFor(key("R", { altKey: true, shiftKey: true, code: "KeyR" })), undefined);
  assert.equal(shortcutFor(key("/", { ctrlKey: true })), undefined);
  assert.equal(shortcutFor(key("/", { isComposing: true })), undefined);
  assert.equal(shortcutFor(key("Process", { keyCode: 229 })), undefined);
  assert.equal(
    shortcutFor(key("ArrowDown", { altKey: true, defaultPrevented: true })),
    undefined,
  );
});

test("Enter and Escape are never shortcuts, so nothing sends or decides", () => {
  for (const k of ["Enter", "Escape", "Delete", "Backspace", "a", "y"])
    for (const altKey of [false, true])
      assert.equal(shortcutFor(key(k, { altKey })), undefined, k);
  const named = SHORTCUTS.map((s) => s.label.toLowerCase()).join(" ");
  assert.doesNotMatch(named, /send|approve|decline|remove/);
});

test("room steps wrap around at either end", () => {
  const ids = ["local", "a", "b"];
  assert.equal(stepRoom(ids, "a", 1), "b");
  assert.equal(stepRoom(ids, "b", 1), "local");
  assert.equal(stepRoom(ids, "local", -1), "b");
  assert.equal(stepRoom(ids, "gone", 1), "local");
  assert.equal(stepRoom([], "x", 1), "x");
});
