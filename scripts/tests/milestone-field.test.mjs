import test from 'node:test'
import assert from 'node:assert/strict'
import { template, validate } from '../milestone-field.mjs'
const revision = 'a'.repeat(40)
function report() {
  const r = template(); r.revision = revision
  for (const d of r.devices) { d.system = 'linux'; d.packageSha256 = 'b'.repeat(64) }
  return r
}
test('An empty field checklist is incomplete, not passing proof', () => {
  assert.ok(validate(report(), revision).includes('codex.projectAnswer'))
  const r = report()
  for (const key of Object.keys(r.checks)) r.checks[key] = true
  for (const p of Object.values(r.providers)) for (const key of Object.keys(p)) p[key] = key === 'version' ? '1.2.3' : true
  assert.deepEqual(validate(r, revision), [])
})
test('Disallow secrets in arbitrary fields, metadata aliases and wrong commit', () => {
  const r = report()
  assert.throws(() => validate(r, 'c'.repeat(40)))
  assert.throws(() => validate({...r, credentials: 'sample'}, revision))
  r.devices[1].network = 'A'
  assert.throws(() => validate(r, revision))
})
