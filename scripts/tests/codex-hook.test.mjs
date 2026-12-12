import test from 'node:test';
import assert from 'node:assert/strict';
import { Readable } from 'node:stream';
import { realpathSync } from 'node:fs';
import { dirname } from 'node:path';
import { projectEvent, report } from '../pigeon-codex-hook.mjs';

const cwd = realpathSync(process.cwd());
const base = { cwd, session_id: '0194aabc-b4fd-7110-8514-a001a0011001',
  transcript_path: '/private/never-open-or-forward-this.jsonl' };
const start = { ...base, hook_event_name: 'SessionStart', source: 'startup', model: 'fixture', permission_mode: 'default' };
const end = { ...base, hook_event_name: 'SessionEnd', reason: 'other' };

test('only local Codex lifecycle metadata reaches the catalog', async () => {
  for (const source of ['startup', 'resume', 'fork', 'compact', 'clear']) {
    assert.deepEqual(await projectEvent(JSON.stringify({ ...start, source }), cwd),
      { provider: 'codex', project: cwd, sessionId: base.session_id, event: 'start' });
  }
  const calls = [];
  const bytes = Buffer.from(JSON.stringify(end));
  await report(Readable.from([bytes.subarray(0, 5), bytes.subarray(5)]), cwd, x => calls.push(x));
  assert.deepEqual(calls, [{ provider: 'codex', project: cwd, sessionId: base.session_id, event: 'end' }]);
});

test('rejects unknown payloads, unapproved projects, prompt events and malformed input', async () => {
  for (const patch of [{ prompt: 'private' }, { source: 'new' }, { hook_event_name: 'Stop' },
    { session_id: ['id'] }, { session_id: '../../' }, { cwd: dirname(cwd) }, { cwd: '.' },
    { transcript_path: {} }, { model: {} }, { permission_mode: 'future' }, { ...end, reason: 'other' }]) {
    assert.equal(await projectEvent(JSON.stringify({ ...start, ...patch }), cwd), null);
  }
  assert.equal(await projectEvent(JSON.stringify(start), undefined), null);
  let calls = 0;
  for (const input of ['null', '[]', '{', ' '.repeat(16384) + JSON.stringify(start), Buffer.from([255])]) {
    await report(Readable.from([Buffer.from(input)]), cwd, () => calls++);
  }
  assert.equal(calls, 0);
});

test('catalog outage does not interrupt Codex', async () => {
  let attempted = false;
  await report(Readable.from([Buffer.from(JSON.stringify(start))]), cwd, async () => {
    attempted = true;
    throw new Error('sensitive error');
  });
  assert.ok(attempted);
});

test('activity requires explicit opt-in and drops all turn content', async () => {
  const common = { ...base, turn_id: 'turn_abc', permission_mode: 'default', model: 'fixture' };
  const submit = { ...common, hook_event_name: 'UserPromptSubmit', prompt: 'private input' };
  const stop = { ...common, hook_event_name: 'Stop', last_assistant_message: 'private reply', stop_hook_active: false };
  const calls = [];
  for (const item of [submit, stop, { ...submit, agent_id: 'subagent' }, { ...stop, prompt: 'injected' },
    { ...submit, prompt: 'x'.repeat(32768) }]) {
    const raw = JSON.stringify(item);
    assert.equal(await projectEvent(raw, cwd), null);
    await report(Readable.from([Buffer.from(raw)]), cwd, data => calls.push(data), true);
  }
  assert.deepEqual(calls, ['active', 'idle'].map(event => ({
    project: cwd, provider: 'codex', sessionId: base.session_id, event,
  })));
});
