import assert from 'node:assert/strict'
import { test } from 'node:test'
import { realpathSync } from 'node:fs'
import { claudeHookSettings, projectClaudeHook } from './pigeon-claude-hook.mjs'

const project = realpathSync('.')
const sample = {
  session_id: '956c0918-ef2b-40ba-9914-6f934aa1face',
  cwd: project, hook_event_name: 'SessionStart', source: 'startup',
  transcript_path: '/sensitive/never-open.jsonl', permission_mode: 'default',
}
const hook = values => projectClaudeHook(project, Buffer.from(JSON.stringify({ ...sample, ...values })))

test('Claude lifecycle projects only the bound project, session handle and state', () => {
  for (const [hook_event_name, event] of Object.entries({
    SessionStart: 'start', UserPromptSubmit: 'active',
    Stop: 'idle', StopFailure: 'idle', SessionEnd: 'end',
  })) {
    assert.deepEqual(hook({ hook_event_name, prompt: 'never copy', last_assistant_message: 'private', error_details: 'private' }),
      { provider: 'claude', project, sessionId: sample.session_id, event })
  }
})

test('rejects cross-project, non-primary, malformed and oversized events', () => {
  for (const value of [{ cwd: project + '/other' }, { cwd: '.' }, { agent_id: 'a' },
    { agent_type: 'Explore' }, { session_id: '../../bad' }, { session_id: 'a'.repeat(129) },
    { session_id: ['foo'] }, { hook_event_name: 'PostToolUse' }, { prompt: 'a'.repeat(65536) }]) {
    assert.throws(() => hook(value))
  }
  for (const raw of [Buffer.from('{'), Buffer.from([0xff]), Buffer.alloc(0)]) {
    assert.throws(() => projectClaudeHook(project, raw))
  }
})

test('opt-in settings constrain all lifecycle events to one fixed command', () => {
  const { hooks } = claudeHookSettings(project)
  assert.deepEqual(Object.keys(hooks), ['SessionStart', 'UserPromptSubmit', 'Stop', 'StopFailure', 'SessionEnd'])
  const command = hooks.SessionStart[0].hooks[0].command
  assert.ok(command.endsWith('"--project" "' + project + '"'))
  for (const list of Object.values(hooks)) {
    assert.deepEqual(list, [{ hooks: [{ type: 'command', command, timeout: 3 }] }])
  }
})

import { spawnSync } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
test('hook CLI and catalog: observe active, idle and end under an isolated home', t => {
  // macOS TMPDIR can begin with /var, a symlink to /private/var. The catalog requires a canonical HOME.
  const home = realpathSync.native(mkdtempSync(join(tmpdir(), 'pigeon-claude-test-')))
  t.after(() => rmSync(home, { recursive: true, force: true }))
  const cwd = fileURLToPath(new URL('.', import.meta.url))
  const env = { HOME: home, USERPROFILE: home }
  function run(args, input) {
    const proc = spawnSync(process.execPath, args, { cwd, env, input, encoding: 'utf8', timeout: 4000 })
    assert.equal(proc.status, 0, proc.stderr)
    assert.equal(proc.stderr, '')
    return proc.stdout
  }
  for (const [name, state] of [['SessionStart','active'],['UserPromptSubmit','active'],['Stop','idle'],['SessionEnd',null]]) {
    const input = JSON.stringify({ ...sample, hook_event_name: name, last_assistant_message: 'private', prompt: 'private' })
    assert.equal(run(['pigeon-claude-hook.mjs', '--project', project], input), '')
    const result = JSON.parse(run(['pigeon-claude-hook.mjs', '--status', project]))
    assert.deepEqual(result, { provider: 'claude', activity: state ?? 'unknown',
      observedAt: state ? result.observedAt : null, inference: 'blocked' })
    if (state) assert.ok(Number.isSafeInteger(result.observedAt))
  }
})
