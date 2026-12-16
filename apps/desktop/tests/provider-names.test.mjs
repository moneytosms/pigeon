import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

test("providerName includes every ACP catalog label", () => {
  const icons = readFileSync(
    new URL("../src/provider-icon.tsx", import.meta.url),
    "utf8",
  );
  const catalog = readFileSync(
    new URL("../../../crates/daemon/src/provider/acp.rs", import.meta.url),
    "utf8",
  );
  const names = new Map(
    [...icons.matchAll(/^\s*(?:"([^"]+)"|(\w+)): "([^"]+)",/gm)].map((m) => [
      m[1] ?? m[2],
      m[3],
    ]),
  );
  const entries = [
    ...catalog.matchAll(/agent!\(\s*"([^"]+)"\s*,\s*"([^"]+)"/g),
  ];
  assert.ok(entries.length > 0);
  for (const [, id, label] of entries)
    assert.equal(names.get(id), label, `${id} label`);
});
