// Instantiate once per authorized consultation, never from a peer-supplied scope.
import { lstatSync, realpathSync } from 'node:fs'
import { isAbsolute } from 'node:path'
import { listSessions, inspectSession, selectSession } from './pigeon-session-catalog.mjs'

function spec(name, description, inspect = false) {
  const properties = inspect ? { id: Object.freeze({ type: 'string', pattern: '^s[1-9][0-9]?$' }) } : {}
  return Object.freeze({ name, description, inputSchema: Object.freeze({
    type: 'object', properties: Object.freeze(properties),
    required: Object.freeze(Object.keys(properties)), additionalProperties: false,
  }) })
}
const tools = Object.freeze([
  spec('pigeon_list', 'List at most eight recent session statuses. No messages or files.'),
  spec('pigeon_find', 'Find a unique recent session; null if none or ambiguous. No messages or files.'),
  spec('pigeon_inspect', 'Refresh a session status using an id returned by list or find.', true),
])

function identity(project) {
  if (typeof project !== 'string' || !isAbsolute(project) || realpathSync.native(project) !== project) throw Error()
  const info = lstatSync(project, { bigint: true })
  if (!info.isDirectory()) throw Error()
  return info.dev + ':' + info.ino
}

function validArgs(name, args) {
  if (!args || typeof args !== 'object' || Array.isArray(args) ||
      ![null, Object.prototype].includes(Object.getPrototypeOf(args))) return false
  const keys = Reflect.ownKeys(args)
  if (name !== 'pigeon_inspect') return keys.length === 0
  if (keys.length !== 1 || keys[0] !== 'id') return false
  const field = Object.getOwnPropertyDescriptor(args, 'id')
  return field.enumerable && typeof field.value === 'string' && /^s[1-9][0-9]?$/.test(field.value)
}

export function createReadTools({ project, provider }) {
  let bound
  try {
    if (!['codex', 'claude', 'agy'].includes(provider)) throw Error()
    bound = identity(project)
  } catch {
    throw Error('Invalid authorized workspace or provider')
  }
  const scope = Object.freeze({ project, provider })
  const handles = new Map()
  let remaining = 5

  function status(row) {
    if (row === null) return null
    const age = Date.now() - row.observedAt
    if (row.provider !== provider || !['active', 'idle'].includes(row.state) ||
        !Number.isSafeInteger(row.observedAt) || age < 0 || age >= 900_000 ||
        typeof row.sessionKey !== 'string' || !/^[a-f0-9]{64}$/.test(row.sessionKey)) throw Error()
    if (!handles.has(row.sessionKey)) handles.set(row.sessionKey, 's' + (handles.size + 1))
    return { id: handles.get(row.sessionKey), provider, state: row.state, ageMinutes: Math.floor(age / 60000) }
  }

  async function call(name, args) {
    if (!remaining) return { ok: false, error: 'budget_exhausted' }
    remaining--
    try {
      if (!tools.some(tool => tool.name === name) || !validArgs(name, args)) return { ok: false, error: 'denied' }
      if (identity(project) !== bound) throw Error()
      let result
      if (name === 'pigeon_list') {
        const rows = await listSessions(scope)
        result = { sessions: rows.slice(0, 8).map(status), more: rows.length > 8 }
      } else if (name === 'pigeon_find') {
        result = { session: status(await selectSession(scope)) }
      } else {
        const sessionKey = [...handles].find(([, id]) => id === args.id)?.[0]
        if (!sessionKey) return { ok: false, error: 'denied' }
        const row = await inspectSession({ ...scope, sessionKey })
        if (row && row.sessionKey !== sessionKey) throw Error()
        result = { session: status(row) }
      }
      if (identity(project) !== bound) throw Error()
      return { ok: true, ...result }
    } catch {
      return { ok: false, error: 'unavailable' }
    }
  }
  return Object.freeze({ tools, call })
}
