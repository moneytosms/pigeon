// Local owner-only hook sink. Never accept lifecycle data from room messages.
import { createHmac, randomBytes } from 'node:crypto';
import {
  closeSync, constants, fstatSync, fsyncSync, lstatSync, mkdirSync, openSync,
  readFileSync, realpathSync, renameSync, rmdirSync, unlinkSync, writeFileSync,
} from 'node:fs';
import { homedir } from 'node:os';
import { isAbsolute, join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';

const FRESH = 15 * 60_000;
const RETAIN = 24 * 60 * 60_000;
const LIMIT = 512;
const MAX_BYTES = 192 * 1024;
const providers = new Set(['codex', 'claude', 'agy']);
const events = new Set(['start', 'active', 'idle', 'end']);
const digest = /^[a-f0-9]{64}$/;
const check = ok => { if (!ok) throw Error('Invalid local session metadata'); };

function workspace(project) {
  check(typeof project === 'string' && isAbsolute(project) && realpathSync.native(project) === project);
  const info = lstatSync(project, { bigint: true });
  check(info.isDirectory());
  return [project, String(info.dev), String(info.ino)];
}

function privateEntry(info, directory) {
  check(directory ? info.isDirectory() : info.isFile() && info.nlink === 1);
  if (process.getuid) check(info.uid === process.getuid() && !(info.mode & 0o077));
}

function load(file) {
  let stat;
  try { stat = lstatSync(file); } catch (err) {
    if (err.code !== 'ENOENT') throw err;
    return { version: 1, salt: randomBytes(32).toString('hex'), rows: [] };
  }
  privateEntry(stat, false);
  const fd = openSync(file, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0));
  let db;
  try {
    const info = fstatSync(fd);
    privateEntry(info, false);
    check(info.ino === stat.ino && info.dev === stat.dev && info.size <= MAX_BYTES);
    db = JSON.parse(readFileSync(fd, 'utf8'));
  } finally { closeSync(fd); }
  check(db.version === 1 && typeof db.salt === 'string' && digest.test(db.salt)
    && Array.isArray(db.rows) && db.rows.length <= LIMIT && Object.keys(db).length === 3);
  const seen = new Set();
  for (const row of db.rows) {
    check(Object.keys(row).length === 5 && providers.has(row.provider) && events.has(row.event)
      && typeof row.projectKey === 'string' && digest.test(row.projectKey)
      && typeof row.sessionKey === 'string' && digest.test(row.sessionKey)
      && !seen.has(row.sessionKey) && Number.isSafeInteger(row.observedAt) && row.observedAt > 0);
    seen.add(row.sessionKey);
  }
  return db;
}

function save(file, db) {
  const bytes = JSON.stringify(db);
  check(Buffer.byteLength(bytes) <= MAX_BYTES);
  const temporary = file + '.' + randomBytes(16).toString('hex');
  const fd = openSync(temporary, 'wx', 0o600);
  try {
    try {
      writeFileSync(fd, bytes);
      fsyncSync(fd);
    } finally { closeSync(fd); }
    renameSync(temporary, file);
  } catch (err) {
    try { unlinkSync(temporary); } catch {}
    throw err;
  }
}

async function transaction(project, fn) {
  const identity = workspace(project);
  const home = homedir();
  check(isAbsolute(home) && realpathSync.native(home) === home);
  const homeInfo = lstatSync(home);
  check(homeInfo.isDirectory());
  if (process.getuid) check(homeInfo.uid === process.getuid() && !(homeInfo.mode & 0o022));
  const dir = join(home, '.pigeon-sessions');
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  privateEntry(lstatSync(dir), true);
  const lock = join(dir, 'writer.lock');
  for (let attempt = 0; ; attempt++) {
    try { mkdirSync(lock, { mode: 0o700 }); break; } catch (err) {
      if (err.code !== 'EEXIST' || attempt >= 40) throw err;
      await pause(10 + Math.random() * 20);
    }
  }
  try {
    const file = join(dir, 'catalog.json');
    const db = load(file);
    const now = Date.now();
    const before = db.rows.length;
    db.rows = db.rows.filter(row => row.observedAt > now - RETAIN);
    const key = (...parts) => createHmac('sha256', db.salt).update(JSON.stringify(parts)).digest('hex');
    const projectKey = key('project', ...identity);
    const result = fn({ rows: db.rows, now, projectKey, key });
    if (result === true || db.rows.length !== before) save(file, db);
    return result;
  } finally { rmdirSync(lock); }
}

// Local adapters provide a normalized event, never the provider's raw hook payload.
export async function recordSession({ project, provider, sessionId, event, observedAt }) {
  check(providers.has(provider) && events.has(event)
    && typeof sessionId === 'string' && /^[a-zA-Z0-9_-]{1,128}$/.test(sessionId));
  return transaction(project, ({ rows, now, projectKey, key }) => {
    const at = observedAt === undefined ? now : observedAt;
    check(Number.isSafeInteger(at) && at <= now && at > now - FRESH);
    const sessionKey = key('session', provider, projectKey, sessionId);
    const existing = rows.find(row => row.sessionKey === sessionKey);
    const next = { provider, projectKey, sessionKey, event, observedAt: at };
    if (existing) {
      if (existing.event === 'end' || at < existing.observedAt
        || (at === existing.observedAt && event !== 'end') || event === 'start') return false;
      Object.assign(existing, next);
    } else {
      check(rows.length < LIMIT);
      rows.push(next);
    }
    return true;
  });
}

async function freshSessions({ project, provider }) {
  check(provider === undefined || providers.has(provider));
  return transaction(project, ({ rows, now, projectKey }) => rows
    .filter(row => row.projectKey === projectKey
      && (provider === undefined || provider === row.provider) && row.event !== 'end'
      && row.observedAt > now - FRESH && row.observedAt <= now)
    .map(row => ({ provider: row.provider, sessionKey: row.sessionKey,
      state: row.event === 'idle' ? 'idle' : 'active', observedAt: row.observedAt })));
}

export async function selectSession(scope) {
  const matches = await freshSessions(scope);
  return matches.length === 1 ? matches[0] : null;
}

export async function listSessions(scope) {
  const matches = await freshSessions(scope);
  return matches.sort((a, b) => b.observedAt - a.observedAt
    || (a.sessionKey < b.sessionKey ? -1 : a.sessionKey > b.sessionKey ? 1 : 0)).slice(0, 32);
}

export async function inspectSession({ project, provider, sessionKey }) {
  check(typeof sessionKey === 'string' && digest.test(sessionKey));
  const matches = await freshSessions({ project, provider });
  return matches.find(row => row.sessionKey === sessionKey) ?? null;
}
