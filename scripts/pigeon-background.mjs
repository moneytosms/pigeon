// Local only. The trusted companion authenticates the signed relay event and
// checks live membership *before* calling this policy. A JSON "verified" flag
// alone is not proof. Never expose this object as a remote authorization API.
import { isAbsolute } from "node:path";

const minute = 60_000;
const validId = value => typeof value === "string" && /^[A-Za-z0-9_-]{43}$/.test(value);
const intents = /^(?:status|session status|are you active|are you (?:still )?working|any updates|what is your status)\??$/i;
const testIntents = /^(?:are the tests passing|test status)\??$/i;
const fields = new Set(["roomId", "authorId", "targetId", "id", "createdAt", "origin", "verified", "text"]);
const labels = new Map([["codex", "Codex"], ["claude", "Claude Code"], ["agy", "Antigravity"]]);

// Render only a closed vocabulary. No session keys, messages, file paths,
// generated summaries or provider-controlled strings cross this boundary.
function render(session, now) {
  if (!session || !labels.has(session.provider) ||
      !["start", "active", "idle"].includes(session.state) ||
      typeof session.sessionKey !== "string" || !/^[a-f0-9]{64}$/.test(session.sessionKey) ||
      !Number.isSafeInteger(session.observedAt) ||
      session.observedAt > now || now - session.observedAt > 5 * minute) return null;
  return labels.get(session.provider) + " session: " + (session.state === "start" ? "started" : session.state) + " at last check.";
}

// A separate owner-approved observation, never inferred from session activity,
// command exit status, agent prose or remote content. No verdict on mergeability.
function renderTests(snapshot, workspace, now) {
  if (!snapshot || snapshot.authorized !== true || snapshot.workspace !== workspace ||
      !Number.isSafeInteger(snapshot.observedAt) || snapshot.observedAt > now ||
      now - snapshot.observedAt > 5 * minute) return null;
  const {passed, failed, pending} = snapshot;
  if (![passed, failed, pending].every(n => Number.isSafeInteger(n) && n >= 0) ||
      passed + failed + pending > 1_000_000 || passed + failed + pending === 0) return null;
  return `Last local test report: ${passed} passed, ${failed} failed, ${pending} pending.`;
}

export function createBackgroundPolicy({workspace, lookup, now = Date.now}) {
  if (typeof workspace !== "string" || !isAbsolute(workspace) ||
      typeof lookup !== "function" || typeof now !== "function") throw new TypeError("Invalid local policy");
  let grant = null;
  // Re-arming must not clear replay or rate limits. Start disabled on restart;
  // the new grant excludes any message predating that owner action.
  const seen = new Map();
  let recent = [];
  let lastTime = 0;

  function pause() {
    grant = null;
  }

  function clock() {
    const t = now();
    if (!Number.isSafeInteger(t) || t < lastTime) {
      pause();
      return null;
    }
    lastTime = t;
    return t;
  }

  function enable(request) {
    pause();
    const {roomId, ownerId, memberIds, clarify = false} = request ?? {};
    const start = clock();
    if (start === null || !validId(roomId) || !validId(ownerId) ||
        !Array.isArray(memberIds) || memberIds.length < 1 || memberIds.length > 64 ||
        ![...memberIds].every(validId) || memberIds.includes(ownerId) ||
        new Set(memberIds).size !== memberIds.length || typeof clarify !== "boolean") throw new TypeError("Invalid background grant");
    const expiresAt = start + 60 * minute;
    grant = {roomId, ownerId, members: new Set(memberIds), clarify, start, expiresAt};
    return {expiresAt};
  }

  async function answer(event) {
    const t = clock();
    const current = grant;
    if (!current || t === null || t >= current.expiresAt || !event ||
        Object.keys(event).some(key => !fields.has(key)) ||
        event.verified !== true || event.origin !== "human" ||
        event.roomId !== current.roomId || event.targetId !== current.ownerId ||
        !current.members.has(event.authorId) || !validId(event.id) ||
        !Number.isSafeInteger(event.createdAt) || event.createdAt < current.start ||
        event.createdAt > t || t - event.createdAt > minute ||
        typeof event.text !== "string" || event.text.length > 80) return null;
    const intent = testIntents.test(event.text) ? "tests" : "session";
    if (intent === "session" && !intents.test(event.text)) return null;

    for (const [id, until] of seen) if (until < t) seen.delete(id);
    recent = recent.filter(item => t - item.time < minute);
    if (seen.has(event.id) || recent.length >= 6 ||
        recent.some(item => item.author === event.authorId && t - item.time < 15_000)) return null;

    // Reserve synchronously, including failed/ambiguous requests. No repeated
    // polling, no re-dispatch of one signed event during in-flight discovery.
    const created = event.createdAt;
    seen.set(event.id, created + minute);
    recent.push({time: t, author: event.authorId});
    try {
      const session = await lookup({workspace, intent});
      const end = clock();
      if (end === null || grant !== current || end >= current.expiresAt || end - created > minute)
        return null;
      const fact = intent === "tests" ? renderTests(session, workspace, end) : render(session, end);
      if (fact || !current.clarify) return fact;
      return intent === "tests"
        ? "I don't have a recent approved test report. Which check are you asking about?"
        : "I can't confirm a recent session status. Which workstream are you asking about?";
    } catch {
      return null;
    }
  }

  return Object.freeze({enable, pause, cancel: pause, answer});
}
