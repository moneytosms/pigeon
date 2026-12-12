// One-shot, owner-invoked CLI, never a bridge endpoint or provider tool.
// No workspace traversal, worker transcripts, file contents, or network.
import { constants as C, closeSync, fstatSync, lstatSync, mkdirSync, mkdtempSync,
  openSync, readSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";
import { spawnSync } from "node:child_process";
import { readRecord } from "./consult-record.mjs";

function requireSafe(ok) {
  if (!ok) throw new Error("Unavailable local evidence");
}

function owned(stat) {
  requireSafe(stat.uid === process.getuid() && !(stat.mode & 0o022));
  return [stat.dev, stat.ino, stat.ctimeMs, stat.size].join(":");
}

function directory(path) {
  const info = lstatSync(path);
  requireSafe(info.isDirectory() && realpathSync(path) === path);
  owned(info);
}

function regular(info, limit) {
  requireSafe(info.isFile() && info.nlink === 1 && info.size > 0 && info.size <= limit);
  return owned(info);
}

function metadata(path, limit) {
  const before = regular(lstatSync(path), limit);
  const fd = openSync(path, C.O_RDONLY | C.O_NOFOLLOW | C.O_NONBLOCK);
  try {
    const info = fstatSync(fd);
    requireSafe(regular(info, limit) === before);
    const data = Buffer.alloc(info.size);
    requireSafe(readSync(fd, data) === data.length && regular(fstatSync(fd), limit) === before);
    return data.toString("latin1");
  } finally { closeSync(fd); }
}

function head() {
  const ref = metadata(".git/HEAD", 512).replace(/\n$/, "");
  if (/^[a-f0-9]{40}$/.test(ref)) return ref;
  requireSafe(/^ref: refs\/heads\/[a-zA-Z0-9._/-]+$/.test(ref));
  const name = ref.slice(5);
  const parts = name.split("/");
  requireSafe(parts.every(p => p && !p.startsWith(".") && !p.endsWith(".lock")));
  let path = realpathSync(".git");
  for (const part of parts.slice(0, -1)) {
    path = join(path, part);
    if (!lstatSync(path, { throwIfNoEntry: false })) break;
    directory(path);
  }
  const loose = ".git/" + name;
  if (lstatSync(loose, { throwIfNoEntry: false })) {
    const oid = metadata(loose, 41).replace(/\n$/, "");
    requireSafe(/^[a-f0-9]{40}$/.test(oid));
    return oid;
  }
  const packed = metadata(".git/packed-refs", 1024 * 1024).split("\n")
    .filter(line => line.slice(40) === " " + name && /^[a-f0-9]{40} /.test(line));
  requireSafe(packed.length === 1);
  return packed[0].slice(0, 40);
}

function staged(root) {
  const objects = join(root, ".git/objects");
  directory(objects);
  for (const part of ["info", "pack"]) {
    if (lstatSync(join(objects, part), { throwIfNoEntry: false })) directory(join(objects, part));
  }
  for (const part of ["alternates", "http-alternates"]) {
    requireSafe(!lstatSync(join(objects, "info", part), { throwIfNoEntry: false }));
  }
  const index = join(root, ".git/index");
  const indexIdentity = () => regular(lstatSync(index), 16 * 1024 * 1024);
  const before = indexIdentity();
  const commit = head();
  // Only expose an anonymous HEAD, index and object database to Git. Do not
  // load repository config, attributes from the worktree, hooks or remotes.
  const temp = mkdtempSync(join(realpathSync("/tmp"), "pigeon-evidence-"));
  try {
    mkdirSync(join(temp, "refs"));
    writeFileSync(join(temp, "HEAD"), commit + "\n", { flag: "wx", mode: 0o600 });
    const { status, error } = spawnSync("/usr/bin/git", [
      "--no-pager", "--no-optional-locks", "-c", "core.fsmonitor=false",
      "diff-index", "--cached", "--quiet", "--no-ext-diff", "--no-textconv",
      "--ignore-submodules=all", "--no-renames", "HEAD", "--",
    ], { cwd: temp, timeout: 2500, killSignal: "SIGKILL", stdio: "ignore",
      shell: false, env: {
        PATH: "/usr/bin:/bin", HOME: temp, GIT_DIR: temp, GIT_INDEX_FILE: index,
        GIT_OBJECT_DIRECTORY: objects, GIT_CONFIG_NOSYSTEM: "1",
        GIT_CONFIG_GLOBAL: "/dev/null", GIT_NO_LAZY_FETCH: "1",
        GIT_NO_REPLACE_OBJECTS: "1", GIT_TERMINAL_PROMPT: "0", GIT_ALLOW_PROTOCOL: "",
      } });
    requireSafe(!error && (status === 0 || status === 1));
    requireSafe(indexIdentity() === before && head() === commit);
    return status === 1;
  } finally { rmSync(temp, { recursive: true, force: true }); }
}

function snapshot(args) {
  const [flag, root, checks] = args;
  requireSafe((args.length === 2 || (args.length === 3 && checks === "--include-checks")) &&
    flag === "--project" && isAbsolute(root) && ["linux", "darwin"].includes(process.platform));
  directory(root);
  process.chdir(root); // Dedicated one-shot process, not importable by a peer.
  directory(join(root, ".git"));
  const git = { stagedChangesExcludingSubmodules: staged(root), observedAt: Date.now() };
  if (!checks) return { version: 1, git };
  const { observedAt, passed, failed, pending } = readRecord();
  return { version: 1, git, checks: { observedAt, passed, failed, pending } };
}

if (import.meta.main) {
  try { console.log(JSON.stringify(snapshot(process.argv.slice(2)))); }
  catch {
    console.error("Local evidence unavailable. Use --project /absolute/canonical/repo [--include-checks] with an owned Git checkout and fresh checks if requested.");
    process.exitCode = 2;
  }
}
