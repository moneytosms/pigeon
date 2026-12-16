import test from "node:test";
import assert from "node:assert/strict";
import { placePopover, typeaheadIndex } from "../src/ui/behavior.ts";

test("typeahead skips disabled items and wraps from the active item", () => {
  const items = [
    { label: "Alpha" },
    { label: "Able", disabled: true },
    { label: "Beta" },
  ];
  assert.equal(typeaheadIndex(items, "a", 0), 0);
  assert.equal(typeaheadIndex(items, "b", 0), 2);
});
test("popover flips above and clamps to the viewport", () => {
  const p = placePopover(
    { left: 380, right: 410, top: 430, bottom: 460, width: 30 },
    { width: 420, height: 480 },
    { width: 260, height: 300 },
  );
  assert.equal(p.flip, true);
  assert.equal(p.left, 152);
  assert.ok(p.top >= 8);
});
