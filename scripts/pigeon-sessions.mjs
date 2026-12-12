#!/usr/bin/env node
// Read-only local tool. Never route room text or model-generated argv here.
import { inspectSession, listSessions, selectSession } from './pigeon-session-catalog.mjs';

function usage() {
  throw new Error('invalid invocation');
}

async function run([action, ...args]) {
  const inspect = action === 'inspect' || action === 'enter';
  if (!inspect && action !== 'list' && action !== 'find') usage();
  if (args.length > 6 || args.length % 2) usage();
  const options = new Map();
  for (let i = 0; i < args.length; i += 2) {
    const flag = args[i];
    if (!['--project', '--provider', '--id'].includes(flag)
      || options.has(flag) || !args[i + 1]) usage();
    options.set(flag, args[i + 1]);
  }
  const pinned = process.env.PIGEON_SESSION_PROJECT;
  const project = options.get('--project') ?? pinned;
  if (!project || (pinned !== undefined && project !== pinned) || inspect !== options.has('--id')) usage();
  const scope = { project, provider: options.get('--provider') };
  if (action === 'list') return { sessions: await listSessions(scope) };
  if (action === 'find') return { session: await selectSession(scope) };
  return { session: await inspectSession({ ...scope, sessionKey: options.get('--id') }) };
}

try {
  console.log(JSON.stringify(await run(process.argv.slice(2))));
} catch {
  // Filesystem error messages contain private paths. Never print the underlying error.
  console.error(JSON.stringify({ error: 'Invalid session request or unavailable local catalog' }));
  process.exitCode = 1;
}
