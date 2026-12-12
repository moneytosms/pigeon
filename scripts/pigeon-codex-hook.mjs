#!/usr/bin/env node
// Local command hook, never a provider client. Activity hooks return only {}: Codex
// interprets SessionStart output as additional developer context.
import { realpath, stat } from 'node:fs/promises';
import { isAbsolute } from 'node:path';
import { pathToFileURL } from 'node:url';

const common = ['session_id', 'cwd', 'transcript_path', 'hook_event_name', 'model'];
const starts = new Set(['startup', 'resume', 'clear', 'compact', 'fork']);
const modes = new Set(['default', 'acceptEdits', 'plan', 'dontAsk', 'bypassPermissions']);
const limit = 16 * 1024;

function pathString(value) {
  return typeof value === 'string' && value.length <= 4096 &&
    !/[\x00-\x1f\x7f]/.test(value) && isAbsolute(value);
}

export async function projectEvent(raw, project, activity = false) {
  if (!pathString(project) || typeof raw !== 'string' || Buffer.byteLength(raw) > limit) return null;
  let payload;
  try { payload = JSON.parse(raw); } catch { return null; }
  if (!payload || typeof payload !== 'object' || Array.isArray(payload)) return null;
  const { hook_event_name: name, session_id: sessionId, cwd, source, reason,
    transcript_path: transcript, model, permission_mode: mode } = payload;
  let event;
  let extra;
  if (mode !== undefined && !modes.has(mode)) return null;
  if (activity) {
    if (typeof payload.turn_id !== 'string' || !/^[A-Za-z0-9_-]{1,128}$/.test(payload.turn_id)) return null;
    extra = ['turn_id', 'permission_mode'];
    if (name === 'UserPromptSubmit' && typeof payload.prompt === 'string') {
      event = 'active';
      extra.push('prompt');
    } else if (name === 'Stop' && typeof payload.stop_hook_active === 'boolean' &&
        (payload.last_assistant_message === null || typeof payload.last_assistant_message === 'string')) {
      event = 'idle';
      extra.push('stop_hook_active', 'last_assistant_message');
    } else return null;
  } else if (name === 'SessionStart' && starts.has(source)) {
    event = 'start';
    extra = ['source', 'permission_mode'];
  } else if (name === 'SessionEnd' && reason === 'other') {
    event = 'end';
    extra = ['reason'];
  } else return null;
  const keys = [...common, ...extra];
  if (Object.keys(payload).some(key => !keys.includes(key)) ||
      typeof sessionId !== 'string' || !/^[A-Za-z0-9_-]{1,128}$/.test(sessionId) ||
      (model !== undefined && (typeof model !== 'string' || model.length > 256)) ||
      (transcript != null && typeof transcript !== 'string') ||
      !pathString(cwd) || cwd !== project) return null;
  // Never resolve a path supplied only by the event. Require a canonical
  // owner-selected directory, not its aliases, parents, or subdirectories.
  if (await realpath(project) !== project || !(await stat(project)).isDirectory()) return null;
  return { project, provider: 'codex', sessionId, event };
}

export async function report(input, project, record, activity = false) {
  try {
    let size = 0;
    const chunks = [];
    for await (const chunk of input) {
      size += chunk.length;
      if (size > limit) {
        chunks.length = 0;
        continue; // drain the pipe so the parent doesn't see a broken pipe
      }
      chunks.push(chunk);
    }
    if (size > limit) return;
    const data = await projectEvent(new TextDecoder('utf8', { fatal: true }).decode(Buffer.concat(chunks)), project, activity);
    if (data) await record(data);
  } catch {
    // Discovery is best effort. Never write sensitive errors to the host.
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href &&
    process.argv.length === 4 && ['--project', '--activity-project'].includes(process.argv[2])) {
  const activity = process.argv[2] === '--activity-project';
  const finish = () => {
    if (activity) process.stdout.write('{}\n');
  };
  const timer = setTimeout(() => { finish(); process.exit(0); }, 1500);
  await report(process.stdin, process.argv[3], async data => {
    const { recordSession } = await import('./pigeon-session-catalog.mjs');
    await recordSession(data);
  }, activity);
  clearTimeout(timer);
  finish();
}
