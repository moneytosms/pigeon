// Only the test harness launches Node; the review command never spawns tools.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import test from "node:test";

const script = fileURLToPath(new URL("../../../scripts/consult-preview.mjs", import.meta.url));
function run(args) {
  const result = spawnSync(process.execPath, [script, ...args], {
    encoding: "utf8", input: "approve\n", timeout: 5000, maxBuffer: 8192,
  });
  assert.ifError(result.error);
  assert.equal(result.status, 2);
  assert.equal(result.stderr, "");
  assert.doesNotMatch(result.stdout, /private marker|checks passed|Reviewing locally/);
  return result.stdout;
}

test("terminal preview never treats piped text as a local confirmation", () => {
  assert.match(run([]), /interactive terminal/);
  assert.match(run(["--counts", "8", "1", "1"]), /interactive terminal/);
  assert.match(run(["--live"]), /Unavailable/);
  for (const args of [
    ["--counts", "8", "-1", "0"], ["--counts", "10000", "1", "1"],
    ["--counts", "1", "1"], ["--counts", "1", "1", "2", "extra"],
    ["private marker"], ["--counts", "2", "private marker", "0"],
  ]) assert.match(run(args), /^Usage:/);
});
