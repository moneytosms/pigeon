// Shared format for one explicitly requested Node test run. Never enumerate
// directories, inspect worker transcripts, or accept a path from a message.
import { constants as C, closeSync, fstatSync, lstatSync, openSync, readSync, writeFileSync } from "node:fs";
import { createHash, randomUUID } from "node:crypto";
import { join } from "node:path";

const filename = ".pigeon-checks-v1";
const limit = 256;
const reject = () => { throw new Error("Unavailable local record"); };
const id = () => randomUUID().replaceAll("-", "");

function project(root = ".") {
  if (!["linux", "darwin"].includes(process.platform) || !C.O_NOFOLLOW || !C.O_NONBLOCK) reject();
  const dir = lstatSync(root, { bigint: true });
  if (!dir.isDirectory() || dir.uid !== BigInt(process.getuid()) || dir.mode & 0o022n) reject();
  // An opaque local binding, not proof of an authenticated worker identity.
  return createHash("sha256").update("pigeon.checks.v1:" + dir.dev + ":" + dir.ino)
    .digest("hex").slice(0, 32);
}

const count = n => Number.isSafeInteger(n) && n >= 0 && n <= 10_000;
export function recordSummary(data) {
  const { tests, passed, failed, cancelled, skipped, todo } = data.counts;
  if (![tests, passed, failed, cancelled, skipped, todo].every(count) ||
      typeof data.success !== "boolean" || data.file !== undefined || data.entryFile !== undefined ||
      tests !== passed + failed + cancelled + skipped + todo ||
      data.success !== (failed === 0 && cancelled === 0)) reject();
  // Skipped, cancelled and TODO checks cannot establish a passing run.
  const line = ["v1", project(), id(), Date.now(), passed, failed, cancelled + skipped + todo].join(" ") + "\n";
  const fd = openSync(filename, C.O_WRONLY | C.O_CREAT | C.O_EXCL | C.O_NOFOLLOW, 0o600);
  try { writeFileSync(fd, line); } finally { closeSync(fd); }
}

function identity(s) {
  if (!s.isFile() || s.uid !== BigInt(process.getuid()) || s.nlink !== 1n ||
      (s.mode & 0o7777n) !== 0o600n || s.size < 1n || s.size > BigInt(limit)) reject();
  return [s.dev, s.ino, s.ctimeNs, s.mtimeNs, s.size].join(":");
}

export function readRecord(root = ".") {
  const local = project(root);
  const path = join(root, filename);
  const before = identity(lstatSync(path, { bigint: true }));
  const fd = openSync(path, C.O_RDONLY | C.O_NOFOLLOW | C.O_NONBLOCK);
  try {
    const stat = fstatSync(fd, { bigint: true });
    if (identity(stat) !== before) reject();
    const bytes = Buffer.alloc(limit + 1);
    const size = readSync(fd, bytes, 0, bytes.length, 0);
    if (size !== Number(stat.size) || identity(fstatSync(fd, { bigint: true })) !== before ||
        identity(lstatSync(path, { bigint: true })) !== before) reject();
    const line = bytes.toString("latin1", 0, size);
    const match = /^v1 ([0-9a-f]{32}) ([0-9a-f]{32}) ([0-9]{13}) ((?:0|[1-9][0-9]{0,4})) ((?:0|[1-9][0-9]{0,4})) ((?:0|[1-9][0-9]{0,4}))\n$/.exec(line);
    if (!match || match[1] !== local) reject();
    const [observedAt, passed, failed, pending] = match.slice(3).map(Number);
    const now = Date.now();
    if (observedAt > now || now - observedAt >= 900_000 || !count(passed + failed + pending)) reject();
    return Object.freeze({ project: local, event: match[2], observedAt, passed, failed, pending,
      fingerprint: before + ":" + createHash("sha256").update(line).digest("hex") });
  } finally { closeSync(fd); }
}

// All four identifiers are local-only. This is explicitly NOT a room grant.
export function observation(record) {
  const { project, event, observedAt, passed, failed, pending } = record;
  return { event, observedAt, passed, failed, pending,
    scope: Object.freeze({ owner: id(), room: id(), channel: id(), project,
      epoch: 1, revision: 1, expiresAt: Date.now() + 60_000 }) };
}
