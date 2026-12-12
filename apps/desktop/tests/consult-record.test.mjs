import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, linkSync, mkdirSync, mkdtempSync, readFileSync,
  rmSync, statSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { createRule } from "../../../scripts/consult-rule.mjs";

const local = ["linux", "darwin"].includes(process.platform);
const script = name => fileURLToPath(new URL("../../../scripts/" + name, import.meta.url));
const record = ".pigeon-checks-v1";
const read = `import {readRecord} from ${JSON.stringify(new URL("../../../scripts/consult-record.mjs", import.meta.url))};
  try { const { passed, failed, pending } = readRecord(); console.log([passed,failed,pending].join(",")); }
  catch { process.exitCode=2; }`;

function workspace(t) {
  const cwd = mkdtempSync(join(tmpdir(), "pigeon-record-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  return cwd;
}
function run(cwd, ...args) {
  const result = spawnSync(process.execPath, args, { cwd, timeout: 8000,
    encoding: "utf8", maxBuffer: 8192, input: "approve\n", env: { LANG: "C" } });
  assert.ifError(result.error);
  assert.equal(result.stderr, "");
  assert.doesNotMatch(result.stdout, /secret marker/);
  return result;
}
function collect(cwd, source) {
  writeFileSync(join(cwd, "case.mjs"), 'import test from "node:test";\n' + source);
  return run(cwd, "--test", "--test-reporter=" + script("consult-reporter.mjs"), "case.mjs");
}

test("the fixed rule accepts only bounded totals and never calls a provider", () => {
  const engine = globalThis.WebAssembly;
  try {
    globalThis.WebAssembly = undefined;
    assert.throws(createRule);
  } finally { globalThis.WebAssembly = engine; }
  const rule = createRule();
  assert.match(rule(10_000, 0, 0), /passed/);
  assert.match(rule(2, 1, 1), /failing/);
  assert.match(rule(0, 0, 0), /Incomplete/);
  assert.match(rule(2, 0, 2), /Incomplete/);
  for (const n of [-1, 0.1, "1", Infinity, 10_000]) assert.throws(() => rule(n, 1, 1));
});

test("opt-in Node reporter stores only owner-readable final totals and never overwrites", {skip: !local}, t => {
  const cwd = workspace(t);
  const result = collect(cwd, `test("secret marker", () => { console.log("secret marker"); });
    test.skip("secret marker", () => {}); test.todo("secret marker");`);
  assert.equal(result.status, 0);
  assert.match(result.stdout, /recorded totals/);
  const file = join(cwd, record);
  const original = readFileSync(file, "utf8");
  assert.match(original, /^v1 [0-9a-f]{32} [0-9a-f]{32} [0-9]{13} 1 0 2\n$/);
  assert.equal(statSync(file).mode & 0o777, 0o600);
  assert.equal(run(cwd, "-e", read).stdout.trim(), "1,0,2");
  assert.match(collect(cwd, 'test("x", () => {});').stdout, /no usable/);
  assert.equal(readFileSync(file, "utf8"), original);
  unlinkSync(file);
  assert.equal(collect(cwd, 'test("x", () => { throw Error("secret marker"); });').status, 1);
  assert.equal(run(cwd, "-e", read).stdout.trim(), "0,1,0");
  const piped = run(cwd, script("consult-preview.mjs"), "--recorded");
  assert.equal(piped.status, 2);
  assert.match(piped.stdout, /interactive terminal/);
});

test("stale, linked, copied, malformed, public or oversized records fail closed", {skip: !local}, t => {
  const cwd = workspace(t);
  const file = join(cwd, record);
  collect(cwd, 'test("ok", () => {});');
  const valid = readFileSync(file, "utf8");
  const denied = (dir = cwd) => assert.equal(run(dir, "-e", read).status, 2);
  const other = workspace(t);
  copyFileSync(file, join(other, record));
  denied(other);
  chmodSync(file, 0o644);
  denied();
  chmodSync(file, 0o600);
  const link = join(cwd, "original");
  linkSync(file, link);
  denied();
  unlinkSync(file);
  symlinkSync(link, file);
  denied();
  assert.match(collect(cwd, 'test("ok", () => {});').stdout, /no usable/);
  assert.equal(readFileSync(link, "utf8"), valid);
  unlinkSync(file);
  for (const value of [valid.replace(/ [0-9]{13} /, " 1000000000000 "),
    valid.replace(/ [0-9]{13} /, " 9999999999999 "), valid + "\n", valid.slice(0, -1),
    valid.replace(" 1 0 0", " 10000 1 0"), "secret marker", "a".repeat(257)]) {
    writeFileSync(file, value, { mode: 0o600 });
    denied();
  }
  unlinkSync(file);
  mkdirSync(file);
  denied();
});

test("terminal review reads a real test summary and discards changed evidence", {skip: !local}, () => {
  const result = spawnSync("python3", [script("tests/consult-pty.py"), process.execPath, script("consult-preview.mjs")],
    { timeout: 22000, encoding: "utf8", maxBuffer: 8192 });
  assert.ifError(result.error);
  assert.equal(result.status, 0, result.stderr);
});
