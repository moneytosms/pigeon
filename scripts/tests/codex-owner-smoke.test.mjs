import test from 'node:test'
import assert from 'node:assert/strict'
import { resolve } from 'node:path'
import { smoke } from '../codex-owner-smoke.mjs'

const args = ['--live', resolve('fixture/codex')]

test('no implicit live checks or extra arguments', async () => {
  let calls = 0
  for (const bad of [[], [args[1]], ['--live', 'codex'], [...args, 'prompt']])
    assert.equal((await smoke(bad, () => calls++))[0], 2)
  assert.equal(calls, 0)
})

test('one isolated synthetic challenge with no access to room or tools', async () => {
  const requests = []
  const [status] = await smoke(args, async request => {
    requests.push(request)
    return { provider: 'codex', text: String(request.evidence.passed) }
  })
  assert.equal(status, 0)
  assert.equal(requests.length, 1)
  assert.deepEqual(Object.keys(requests[0]).sort(), ['evidence', 'executable', 'question', 'signal'])
  assert.match(String(requests[0].evidence.passed), /^[1-9][0-9]{4}$/)
})

test('errors and unverified replies remain private and cannot pass', async () => {
  for (const run of [
    () => { throw Error('sensitive') },
    () => ({ provider: 'codex', text: 'sensitive' }),
    r => ({ provider: 'other', text: String(r.evidence.passed) }),
  ]) {
    const [status, message] = await smoke(args, run)
    assert.equal(status, 1)
    assert.doesNotMatch(message, /sensitive/)
  }
})
