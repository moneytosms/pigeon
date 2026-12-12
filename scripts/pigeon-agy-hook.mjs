#!/usr/bin/env node
// Installed by the owner as a native agy hook. This is not a room endpoint.
import { realpath, stat } from 'node:fs/promises';
import { isAbsolute } from 'node:path';
import { pathToFileURL } from 'node:url';

const events = new Map([
  ['SessionStart', 'start'],
  ['PreInvocation', 'active'],
  ['Stop', 'idle'], // End of a turn, not evidence that the CLI exited.
]);

export async function projectEvent(input, root) {
  const event = events.get(input?.hookEventName);
  if (!event || !isAbsolute(root) ||
      typeof input.conversationId !== 'string' ||
      !/^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/i.test(input.conversationId) ||
      !Array.isArray(input.workspacePaths) || input.workspacePaths.length !== 1) return null;
  const project = await realpath(root);
  // Do not resolve paths supplied by a hook (including UNC/network paths).
  if (input.workspacePaths[0] !== project || input.cwd !== project ||
      !(await stat(project)).isDirectory()) return null;
  return { project, provider: 'agy', sessionId: input.conversationId.toLowerCase(), event };
}

async function handle() {
  const chunks = [];
  let size = 0;
  for await (const chunk of process.stdin) {
    size += chunk.length;
    if (size > 65536) return;
    chunks.push(chunk);
  }
  const data = new TextDecoder('utf-8', { fatal: true }).decode(Buffer.concat(chunks));
  const record = await projectEvent(JSON.parse(data), process.argv[2]);
  if (record) {
    const { recordSession } = await import('./pigeon-session-catalog.mjs');
    await recordSession(record);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    if (process.argv.length === 3) await handle();
  } catch {
    // Never echo input, provider diagnostics or paths, even on bad JSON or I/O errors.
  }
  process.stdout.write('{}\n');
}
