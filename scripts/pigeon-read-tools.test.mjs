import test from 'node:test'
import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync, realpathSync, renameSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { createReadTools } from './pigeon-read-tools.mjs'
import { recordSession } from './pigeon-session-catalog.mjs'

function fixture(t) {
  const old = process.env.HOME
  const dir = mkdtempSync(join(realpathSync.native(tmpdir()), 'pigeon-read-'))
  process.env.HOME = dir
  t.after(() => {
    if (old === undefined) delete process.env.HOME
    else process.env.HOME = old
    rmSync(dir, { recursive: true, force: true })
  })
  const project = join(dir, 'private-project')
  mkdirSync(project)
  return { project, provider: 'codex' }
}

test('read tools bind owner and workspace; expose only temporary handles and status', async t => {
  const scope = fixture(t)
  const session = { ...scope, sessionId: 'private-session', event: 'idle', observedAt: Date.now() - 1000 }
  await recordSession(session)
  await recordSession({ ...session, project: process.env.HOME })
  await recordSession({ ...session, provider: 'claude' })
  const { call } = createReadTools(scope)
  const expected = { id: 's1', provider: 'codex', state: 'idle', ageMinutes: 0 }
  assert.deepEqual(await call('pigeon_list', {}), { ok: true, sessions: [expected], more: false })
  assert.deepEqual(await call('pigeon_find', {}), { ok: true, session: expected })
  assert.deepEqual(await call('pigeon_inspect', { id: 's1' }), { ok: true, session: expected })
  await recordSession({ ...scope, sessionId: session.sessionId, event: 'end' })
  assert.deepEqual(await call('pigeon_inspect', { id: 's1' }), { ok: true, session: null })
  assert.equal((await createReadTools(scope).call('pigeon_inspect', { id: 's1' })).error, 'denied')
})

test('reject invalid scopes, replacement directories, unexpected fields and actions', async t => {
  const scope = fixture(t)
  assert.throws(() => createReadTools({ ...scope, project: '.' }))
  assert.throws(() => createReadTools({ ...scope, provider: '*' }))
  const { call } = createReadTools(scope)
  for (const [name, args] of [['exec', {}], ['pigeon_send', {}],
    ['pigeon_list', { project: '/' }], ['pigeon_find', { provider: 'agy' }],
    ['pigeon_inspect', { id: '../private' }], ['pigeon_list', []], ['pigeon_restart', {}]]) {
    assert.deepEqual(await createReadTools(scope).call(name, args), { ok: false, error: 'denied' })
  }
  renameSync(scope.project, scope.project + '-old')
  mkdirSync(scope.project)
  assert.deepEqual(await call('pigeon_list', {}), { ok: false, error: 'unavailable' })
})

test('rejected calls count against the five-call budget even in parallel', async t => {
  const { call } = createReadTools(fixture(t))
  const results = await Promise.all(Array.from({ length: 10 }, () => call('pigeon_send', {})))
  assert.equal(results.filter(row => row.error === 'denied').length, 5)
  assert.equal(results.filter(row => row.error === 'budget_exhausted').length, 5)
})

test('ambiguous sessions are not auto-selected and output is bounded', async t => {
  const scope = fixture(t)
  for (let i = 0; i < 10; i++) await recordSession({ ...scope, sessionId: 'private-' + i, event: 'active' })
  const { call } = createReadTools(scope)
  assert.deepEqual(await call('pigeon_find', {}), { ok: true, session: null })
  const result = await call('pigeon_list', {})
  assert.equal(result.more, true)
  assert.equal(result.sessions.length, 8)
  assert.ok(JSON.stringify(result).length < 768)
  assert.doesNotMatch(JSON.stringify(result), /private|[0-9a-f]{64}/)
})
