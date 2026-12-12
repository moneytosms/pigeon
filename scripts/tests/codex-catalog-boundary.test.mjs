// Offline protocol audit only. Never launch a CLI or open a worker profile.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import test from 'node:test'

const schema = process.env.PIGEON_TEST_SCHEMA

test('a draft is not an existing-worker catalog or session attachment', () => {
  const source = readFileSync(
    new URL('../pigeon-provider-run.mjs', import.meta.url),
    'utf8',
  )
  const calls = Array.from(
    source.matchAll(/\brpc\(\s*['"]([^'"]+)['"]/gu),
    (match) => match[1],
  )
  // The provider may discover available models, but it may not list or
  // attach to existing threads. Runtime ordering is tested separately.
  assert.deepEqual([...new Set(calls)].sort(), [
    'config/read',
    'initialize',
    'mcpServerStatus/list',
    'model/list',
    'thread/start',
    'turn/start',
  ])
})

test(
  'vendor list response is not metadata-only',
  { skip: !schema && 'set PIGEON_TEST_SCHEMA to generated schema root' },
  () => {
    const load = (name) =>
      JSON.parse(readFileSync(join(schema, 'v2', name + '.json'), 'utf8'))
    const params = load('ThreadListParams').properties
    assert.ok(params.cwd && params.useStateDbOnly && params.limit)
    assert.ok(!params.fields && !params.fieldMask && !params.excludePreview)
    const response = load('ThreadListResponse')
    assert.equal(response.properties.data.items.$ref, '#/definitions/Thread')
    assert.ok(response.definitions.Thread.required.includes('preview'))
    assert.equal(response.definitions.Thread.properties.preview.type, 'string')
    const loaded = load('ThreadLoadedListResponse')
    assert.equal(loaded.properties.data.items.type, 'string')
  },
)
