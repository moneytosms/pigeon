import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync, mkdtempSync, realpathSync, rmSync, readdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { projectEvent } from '../pigeon-agy-hook.mjs';

const root = realpathSync(process.cwd());
const sessionId = 'ec33ebf9-0cba-4100-8142-c61503f6c587';
const fixture = {
  hookEventName: 'SessionStart', conversationId: sessionId,
  workspacePaths: [root], cwd: root,
  lastUserInput: 'PRIVATE', transcriptPath: '/PRIVATE', modelName: 'PRIVATE',
};

test('agy hook projects only session presence, never prompt, paths to logs or tool data', async () => {
  for (const [hookEventName, event] of Object.entries({
    SessionStart: 'start', PreInvocation: 'active', Stop: 'idle',
  })) {
    assert.deepEqual(await projectEvent({ ...fixture, hookEventName }, root),
      { project: root, provider: 'agy', sessionId, event });
  }
  for (const override of [{ hookEventName: 'PreToolUse' }, { hookEventName: '__proto__' },
    { workspacePaths: [root, root] }, { workspacePaths: [] }, { cwd: '' },
    { workspacePaths: ['elsewhere'] }, { conversationId: [sessionId] },
    { conversationId: 'bad' }]) {
    assert.equal(await projectEvent({ ...fixture, ...override }, root), null);
  }
});

test('agy malformed and oversized hooks cannot write, echo, inject or block the owner', t => {
  const home = mkdtempSync(join(tmpdir(), 'pigeon-agy-'));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const hook = fileURLToPath(new URL('../pigeon-agy-hook.mjs', import.meta.url));
  for (const input of ['{PRIVATE', JSON.stringify({ ...fixture, lastUserInput: 'x'.repeat(65536) }),
    JSON.stringify({ ...fixture, cwd: 'wrong' })]) {
    const r = spawnSync(process.execPath, [hook, root], {
      input, encoding: 'utf8', env: { HOME: home, USERPROFILE: home, XDG_STATE_HOME: home },
      timeout: 5000,
    });
    assert.equal(r.status, 0);
    assert.equal(r.stdout, '{}\n');
    assert.equal(r.stderr, '');
    assert.deepEqual(readdirSync(home), []);
  }
});

test('native agy hook updates one opaque local catalog record across the turn', t => {
  const home = realpathSync(mkdtempSync(join(tmpdir(), 'pigeon-agy-')));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const hook = fileURLToPath(new URL('../pigeon-agy-hook.mjs', import.meta.url));
  for (const [hookEventName, event] of Object.entries({
    SessionStart: 'start', PreInvocation: 'active', Stop: 'idle',
  })) {
    const r = spawnSync(process.execPath, [hook, root], {
      input: JSON.stringify({ ...fixture, hookEventName }), encoding: 'utf8',
      env: { HOME: home, USERPROFILE: home, XDG_STATE_HOME: home }, timeout: 5000,
    });
    assert.equal(r.status, 0);
    assert.equal(r.stdout, '{}\n');
    assert.equal(r.stderr, '');
    const data = readFileSync(join(home, '.pigeon-sessions', 'catalog.json'), 'utf8');
    for (const secret of [root, sessionId, 'PRIVATE']) assert.equal(data.includes(secret), false);
    const { rows } = JSON.parse(data);
    assert.equal(rows.length, 1);
    assert.equal(rows[0].provider, 'agy');
    assert.equal(rows[0].event, event);
  }
});
