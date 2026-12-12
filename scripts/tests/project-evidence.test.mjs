import test from "node:test";
import assert from "node:assert/strict";
import { chmodSync, existsSync, mkdtempSync, readFileSync, realpathSync, rmSync,
  symlinkSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";
import { join } from "node:path";

const script = fileURLToPath(new URL("../project-evidence.mjs", import.meta.url));
const record = new URL("../consult-record.mjs", import.meta.url).href;
function fixture(t) {
  const root = mkdtempSync(join(realpathSync("/tmp"), "private-project-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  function git(...args) {
    const result = spawnSync("/usr/bin/git", args, { cwd: root, encoding: "utf8",
      env: { HOME: root, PATH: "/usr/bin:/bin", GIT_CONFIG_NOSYSTEM: "1" } });
    assert.equal(result.status, 0, result.stderr);
  }
  git("init", "-b", "private-branch");
  const file = join(root, "private-file");
  writeFileSync(file, "private-code");
  git("add", ".");
  git("-c", "user.email=test@example.org", "-c", "user.name=test",
    "commit", "-m", "private-message");
  const invoke = (...args) => spawnSync(process.execPath, [script, "--project", root, ...args],
    { cwd: "/", encoding: "utf8", env: { GIT_DIR: "/bogus", PATH: root } });
  return { root, git, file, invoke };
}
function accepted(result) {
  assert.equal(result.status, 0, result.stderr);
  assert.equal(result.stderr, "");
  assert.doesNotMatch(result.stdout, /private|example.org|tmp|[a-f0-9]{32}/);
  return JSON.parse(result.stdout);
}
function denied(result) {
  assert.equal(result.status, 2);
  assert.equal(result.stdout, "");
  assert.doesNotMatch(result.stderr, /private|example.org|tmp|[a-f0-9]{32}/);
}

test("reports staged changes only; no worktree reads, hooks, names or index rewrite", t => {
  const { root, git, file, invoke } = fixture(t);
  writeFileSync(file, "private-modified");
  git("pack-refs", "--all");
  assert.equal(accepted(invoke()).git.stagedChangesExcludingSubmodules, false);
  git("add", ".");
  git("config", "core.fsmonitor", join(root, "untrusted-hook"));
  git("config", "diff.external", join(root, "untrusted-hook"));
  writeFileSync(join(root,"untrusted-hook"), "#!/bin/sh\ntouch " + join(root,"ran") + "\n", {mode: 0o700});
  const index = join(root, ".git/index");
  const original = readFileSync(index);
  const result = accepted(invoke());
  assert.deepEqual(result, {version: 1, git: {stagedChangesExcludingSubmodules: true,
    observedAt: result.git.observedAt}});
  assert.ok(Number.isSafeInteger(result.git.observedAt));
  assert.deepEqual(readFileSync(index), original);
  assert.ok(!existsSync(join(root,"ran")));
});

test("only include fresh explicitly recorded aggregate counts if requested", t => {
  const { root, invoke } = fixture(t);
  denied(invoke("--include-checks"));
  const made = spawnSync(process.execPath, ["--input-type=module", "-e",
    'import { recordSummary } from ' + JSON.stringify(record) +
    ';recordSummary({counts:{tests:4,passed:2,failed:1,cancelled:0,skipped:1,todo:0},success:false})'],
    { cwd: root });
  assert.equal(made.status, 0);
  assert.equal(accepted(invoke()).checks, undefined);
  const { checks } = accepted(invoke("--include-checks"));
  assert.deepEqual(checks, { observedAt: checks.observedAt, passed: 2, failed: 1, pending: 1 });
  chmodSync(join(root, ".pigeon-checks-v1"), 0o644);
  denied(invoke("--include-checks"));
});

test("rejects extra arguments, writable roots, alternates, linked HEAD and traversal", t => {
  const { root, invoke } = fixture(t);
  denied(invoke("--project", root));
  denied(invoke("--exec", "private"));
  chmodSync(root, 0o777);
  denied(invoke());
  chmodSync(root, 0o700);
  const alternates = join(root, ".git/objects/info/alternates");
  writeFileSync(alternates, "/private\n");
  denied(invoke());
  rmSync(alternates);
  const head = join(root, ".git/HEAD");
  writeFileSync(head, "ref: refs/heads/../../private\n");
  denied(invoke());
  rmSync(head);
  symlinkSync(join(root, "private-file"), head);
  denied(invoke());
});
