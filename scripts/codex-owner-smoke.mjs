#!/usr/bin/env node
import { randomInt } from 'node:crypto'
import { isAbsolute } from 'node:path'
import { pathToFileURL } from 'node:url'
import { runPigeonProvider } from './pigeon-provider-run.mjs'

// Never accept a room, model, prompt, profile, or provider flags here.
export async function smoke(args, run = runPigeonProvider) {
  const [consent, executable] = args
  if (args.length !== 2 || consent !== '--live' || !isAbsolute(executable))
    return [2, 'Usage: node scripts/codex-owner-smoke.mjs --live /absolute/path/to/codex (uses one provider turn)']

  const passed = randomInt(10000, 100000)
  try {
    const result = await run({
      executable,
      question: 'How many tests passed according to the supplied counts? Reply with just the digits, no punctuation.',
      evidence: { passed, failed: 0, skipped: 0 },
      signal: AbortSignal.timeout(60_000),
    })
    if (result.provider === 'codex' && result.text.trim() === String(passed))
      return [0, 'PASS: Codex returned the synthetic count through the isolated draft runner. Nothing was shared with a room.']
    return [1, 'Inconclusive: reply did not match the expected digits. No answer displayed.']
  } catch {
    return [1, 'Unavailable: check the supported binary, dedicated profile, ChatGPT login and network. See docs/codex-representative.md.']
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [code, message] = await smoke(process.argv.slice(2))
  process.exitCode = code
  console.log(message)
}
