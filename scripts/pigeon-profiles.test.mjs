import test from 'node:test'
import assert from 'node:assert/strict'
import { codexThreadOptions, validateProfile, codexTurnOptions, claudeProfileArgs, agyProfileArgs } from './pigeon-profiles.mjs'

test('no profile leaves all provider defaults alone', () => {
  assert.deepEqual(codexTurnOptions(), {})
  assert.deepEqual(claudeProfileArgs(), [])
  assert.deepEqual(agyProfileArgs(), [])
})

test('Codex requires the exact model slug and supported effort from the local account', () => {
  const p = { model: 'test-model', effort: 'high' }
  const row = { id: 'alternate', model: p.model, supportedReasoningEfforts: [{ reasoningEffort: 'high' }] }
  const out = codexTurnOptions(p, [row])
  assert.deepEqual(out, p)
  assert.ok(Object.isFrozen(out))
  p.effort = 'low'
  assert.equal(out.effort, 'high')
  assert.throws(() => codexTurnOptions(p, [row]))
  assert.throws(() => codexTurnOptions({ effort: 'high' }, [row]))
  for (const models of [null, [], [row, row], [{ ...row, hidden: true }], [{ id: out.model }]]) {
    assert.throws(() => codexTurnOptions(out, models))
  }
  assert.throws(() => codexTurnOptions({ model: 'astra' }, [row]))
})

test('strict provider-specific argument vectors, never parsed as shell text', () => {
  assert.deepEqual(claudeProfileArgs({ effort: 'medium', model: 'sonnet' }),
    ['--model', 'sonnet', '--effort', 'medium'])
  assert.deepEqual(claudeProfileArgs({ model: 'claude-opus-4-6' }), ['--model', 'claude-opus-4-6'])
  assert.deepEqual(agyProfileArgs({ model: 'gemini-4-hydrogen-medium' }), ['--model', 'gemini-4-hydrogen-medium'])
  assert.throws(() => agyProfileArgs({ effort: 'high' }))
  assert.throws(() => claudeProfileArgs({ model: 'gemini-4' }))
})

test('invalid inputs, flags, paths, non-data options, and inherited fields fail closed', () => {
  assert.throws(() => validateProfile('toString'))
  const getter = { get model() { assert.fail('accessor executed') } }
  for (const provider of ['codex', 'claude', 'agy']) {
    for (const raw of [null, [], false, 'x', getter, Object.create({ model: 'opus' }),
      JSON.parse('{"__proto__":{}}'), { argv: [] }, { config: '' }, { sandbox: 'off' },
      { effort: '--help' }, { effort: 'high\n' }, { model: 1 }, { model: ['opus'] }]) {
      assert.throws(() => validateProfile(provider, raw), /Expected|Unsupported/)
    }
    for (const model of ['', '--help', 'a b', 'a;b', 'a\n', 'a\0', '../x', 'a..b', '$x', 'a'.repeat(97)]) {
      assert.throws(() => validateProfile(provider, { model }))
    }
  }
})

test('Codex sends only the documented fields at the correct RPC boundary', () => {
  assert.deepEqual(codexThreadOptions(), {})
  for (const summary of ['auto', 'concise', 'detailed', 'none']) {
    for (const verbosity of ['low', 'medium', 'high']) {
      const profile = { summary, verbosity }
      assert.deepEqual(codexTurnOptions(profile), { summary })
      const options = codexThreadOptions(profile)
      assert.deepEqual(options, { config: { model_verbosity: verbosity } })
      assert.ok(Object.isFrozen(options.config))
    }
  }
  const p = { model: 'test', effort: 'medium', summary: 'none', verbosity: 'high' }
  const models = [{ model: 'test', supportedReasoningEfforts: [{ reasoningEffort: 'medium' }] }]
  assert.deepEqual(codexTurnOptions(p, models), { model: 'test', effort: 'medium', summary: 'none' })
  assert.throws(() => codexTurnOptions(p, []))
})

test('Codex preferences are closed enums and not generic flags or provider overrides', () => {
  for (const raw of [{ summary: 'high' }, { verbosity: 'detailed' }, { verbosity: ['low'] },
    { summary: 'auto\n--help' }, { config: { model_verbosity: 'high' } }, { model_verbosity: 'high' }]) {
    assert.throws(() => codexThreadOptions(raw))
    assert.throws(() => codexTurnOptions(raw))
  }
  for (const validate of [claudeProfileArgs, agyProfileArgs]) {
    assert.throws(() => validate({ summary: 'none' }))
    assert.throws(() => validate({ verbosity: 'low' }))
  }
})
