import { test } from 'node:test';
import assert from 'node:assert/strict';
import { chmodSync, linkSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { recordSession, selectSession } from '../pigeon-session-catalog.mjs';

function fixture(t) {
  const home = realpathSync(mkdtempSync(join(tmpdir(), 'pigeon-catalog-')));
  const variable = process.platform === 'win32' ? 'USERPROFILE' : 'HOME';
  const original = process.env[variable];
  process.env[variable] = home;
  t.after(() => {
    if (original === undefined) delete process.env[variable];
    else process.env[variable] = original;
    rmSync(home, { recursive: true, force: true });
  });
  const project = join(home, 'private-project');
  mkdirSync(project);
  const dir = join(home, '.pigeon-sessions');
  const file = join(dir, 'catalog.json');
  const entry = { project, provider: 'codex', sessionId: 'do-not-store', event: 'start' };
  return { home, project, dir, file, entry };
}

test('returns only fresh unambiguous metadata, never provider IDs or paths', async t => {
  const { project, home, file, entry } = fixture(t);
  assert.equal(await selectSession({ project }), null);
  const observedAt = Date.now() - 500;
  assert.equal(await recordSession({ ...entry, observedAt, title: 'never-save' }), true);
  const selected = await selectSession({ project });
  assert.match(selected.sessionKey, /^[0-9a-f]{64}$/);
  assert.deepEqual(selected, { sessionKey: selected.sessionKey, provider: 'codex', observedAt, state: 'active' });
  assert.equal(await selectSession({ project: home }), null);
  assert.doesNotMatch(readFileSync(file, 'utf8'), /private-project|do-not-store|never-save/);
  await recordSession({ ...entry, provider: 'claude', event: 'idle' });
  assert.equal(await selectSession({ project }), null);
  assert.equal((await selectSession({ project, provider: 'claude' })).state, 'idle');
  await recordSession({ ...entry, sessionId: 'second' });
  assert.equal(await selectSession({ project, provider: 'codex' }), null);
});

test('stale events, replay and closure cannot silently re-enable a session', async t => {
  const { project, entry, file } = fixture(t);
  const now = Date.now();
  t.mock.method(Date, 'now', () => now);
  const add = (event, delta) => recordSession({ ...entry, event, observedAt: now + delta });
  await assert.rejects(add('active', 1));
  await assert.rejects(add('active', -900_000));
  await add('start', -20);
  assert.equal(await add('start', -10), false);
  assert.equal(await add('idle', -10), true);
  assert.equal(await add('active', -11), false);
  assert.equal(await add('end', -10), true);
  assert.equal(await add('active', 0), false);
  assert.equal(await selectSession({ project }), null);
  await recordSession({ ...entry, provider: 'agy' });
  Date.now.mock.mockImplementation(() => now + 900_001);
  assert.equal(await selectSession({ project }), null);
  Date.now.mock.mockImplementation(() => now + 86_400_001);
  await selectSession({ project });
  assert.deepEqual(JSON.parse(readFileSync(file)).rows, []);
});

test('invalid scopes, oversized input, corrupted stores fail closed', async t => {
  const { entry, file } = fixture(t);
  for (const bad of [{ provider: 'other' }, { project: '.' }, { sessionId: '../secret' },
    { sessionId: 'x'.repeat(129) }, { event: 'prompt' }]) {
    await assert.rejects(recordSession({ ...entry, ...bad }));
  }
  await recordSession(entry);
  for (const malformed of ['{}', '[', 'a'.repeat(200_000)]) {
    writeFileSync(file, malformed);
    await assert.rejects(selectSession(entry));
  }
});

test('unsafe owners, aliases and links fail closed', { skip: !process.getuid }, async t => {
  const { entry, file, home, dir, project } = fixture(t);
  const alias = join(home, 'alias');
  symlinkSync(project, alias);
  await assert.rejects(recordSession({ ...entry, project: alias }));
  symlinkSync(project, dir);
  await assert.rejects(recordSession(entry));
  rmSync(dir);
  await recordSession(entry);
  chmodSync(file, 0o644);
  await assert.rejects(selectSession(entry));
  chmodSync(file, 0o600);
  linkSync(file, join(home, 'link'));
  await assert.rejects(selectSession(entry));
  rmSync(file);
  symlinkSync(join(home, 'link'), file);
  await assert.rejects(selectSession(entry));
  chmodSync(dir, 0o755);
  await assert.rejects(selectSession(entry));
});

import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

function invoke(args, pinned) {
  const env = { ...process.env };
  delete env.PIGEON_SESSION_PROJECT;
  if (pinned !== undefined) env.PIGEON_SESSION_PROJECT = pinned;
  const cli = fileURLToPath(new URL('../pigeon-sessions.mjs', import.meta.url));
  const result = spawnSync(process.execPath, [cli, ...args], { env, encoding: 'utf8', timeout: 5000 });
  assert.ifError(result.error);
  assert.doesNotMatch(result.stdout + result.stderr, /do-not-store|private-project|pigeon-catalog-|\.pigeon-sessions/);
  return result;
}

test('actual CLI: owner scope, no ambiguity fallback, exact metadata inspection only', async t => {
  const { entry, project, home } = fixture(t);
  await recordSession(entry);
  const selected = await selectSession({ project });
  const find = invoke(['find', '--project', project]);
  assert.equal(find.status, 0);
  assert.deepEqual(JSON.parse(find.stdout), { session: selected });
  await recordSession({ ...entry, provider: 'agy' });
  assert.deepEqual(JSON.parse(invoke(['find'], project).stdout), { session: null });
  assert.deepEqual(JSON.parse(invoke(['list', '--provider', 'codex'], project).stdout), { sessions: [selected] });
  for (const action of ['enter', 'inspect']) {
    const args = [action, '--id', selected.sessionKey];
    assert.deepEqual(JSON.parse(invoke(args, project).stdout), { session: selected });
    assert.deepEqual(JSON.parse(invoke(args, home).stdout), { session: null });
    assert.deepEqual(JSON.parse(invoke([...args, '--provider', 'agy'], project).stdout), { session: null });
  }
  for (const args of [['send'], ['enter'], ['inspect', '--id', '../oops'], ['list', '--project', home],
    ['find', '--provider', 'codex', '--provider', 'agy'], ['list', '--id', selected.sessionKey],
    ['list', '--provider', 'other'], ['list', '--shell', 'echo'], ['list', '--project']]) {
    const failure = invoke(args, project);
    assert.equal(failure.status, 1);
    assert.equal(failure.stdout, '');
    assert.ok(JSON.parse(failure.stderr).error);
  }
  assert.equal(invoke(['list']).status, 1);
});

test('actual CLI: bounds and stable ordering never resolve an ambiguous scope', async t => {
  const { entry, project } = fixture(t);
  const observedAt = Date.now() - 500;
  for (let i = 0; i < 35; i++) {
    await recordSession({ ...entry, sessionId: String(i), observedAt });
  }
  const { sessions } = JSON.parse(invoke(['list'], project).stdout);
  assert.equal(sessions.length, 32);
  const keys = sessions.map(row => row.sessionKey);
  assert.deepEqual(keys, [...keys].sort());
  assert.deepEqual(JSON.parse(invoke(['find'], project).stdout), { session: null });
});
