#!/usr/bin/env node
// Opt-in, project-local lifecycle bridge. Never open the transcript or use
// anything in the event as an executable, project selector or command line.
import { realpathSync, statSync } from 'node:fs'
import { isAbsolute, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = fileURLToPath(import.meta.url)
const events = new Map([
  ['SessionStart', 'start'], ['UserPromptSubmit', 'active'],
  ['Stop', 'idle'], ['StopFailure', 'idle'], ['SessionEnd', 'end'],
])
const limit = 64 * 1024
function check(ok) {
  if (!ok) throw Error('Claude hook rejected')
}
function canonical(project) {
  check(typeof project === 'string' && isAbsolute(project) &&
    !/[\p{Cc}\p{Bidi_Control}]/u.test(project) && statSync(project).isDirectory())
  return realpathSync(project)
}

export function claudeHookSettings(project) {
  // Commands are evaluated by the hook shell. Only quote known local paths,
  // never interpolate hook data. Unsupported paths fail rather than guessing.
  const command = [process.execPath, here, '--project', canonical(project)]
    .map(part => {
      check(/^[a-zA-Z0-9_ .:/\\-]+$/u.test(part))
      return '"' + part + '"'
    }).join(' ')
  return { hooks: Object.fromEntries([...events.keys()].map(name => [
    name, [{ hooks: [{ type: 'command', command, timeout: 3 }] }],
  ])) }
}

export function projectClaudeHook(project, raw) {
  check(Buffer.isBuffer(raw) && raw.length > 0 && raw.length <= limit)
  const data = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(raw))
  const event = events.get(data?.hook_event_name)
  check(event && typeof data.session_id === 'string' &&
    /^[a-zA-Z0-9_-]{1,128}$/u.test(data.session_id))
  check(!Object.hasOwn(data, 'agent_id') && !Object.hasOwn(data, 'agent_type'))
  const root = canonical(project)
  // Avoid probing paths sent in untrusted JSON. Only the exact configured
  // project can report events; subprojects/worktrees require separate opt-in.
  check(data.cwd === root)
  return { provider: 'claude', project: root, sessionId: data.session_id, event }
}

async function main([mode, project, ...rest]) {
  check(project && !rest.length)
  if (mode === '--settings') {
    console.log(JSON.stringify(claudeHookSettings(resolve(project)), null, 2))
    return
  }
  if (mode === '--status') {
    const { selectSession } = await import('./pigeon-session-catalog.mjs')
    const current = await selectSession({ project: canonical(resolve(project)), provider: 'claude' })
    console.log(JSON.stringify({
      provider: 'claude', activity: current?.state ?? 'unknown',
      observedAt: current?.observedAt ?? null, inference: 'blocked',
    }))
    return
  }
  check(mode === '--project')
  const chunks = []
  let size = 0
  for await (const chunk of process.stdin) {
    size += chunk.length
    check(size <= limit)
    chunks.push(chunk)
  }
  const metadata = projectClaudeHook(project, Buffer.concat(chunks))
  const { recordSession } = await import('./pigeon-session-catalog.mjs')
  await recordSession(metadata)
}

if (import.meta.main) {
  main(process.argv.slice(2)).catch(() => {
    // Exit 2 would block the user's Claude operation. Never echo its input.
    console.error('Pigeon could not update session activity.')
    process.exitCode = 1
  })
}
