# Owner-local lifecycle catalog

This module is not a listener or a provider login. Each owner must install the
corresponding provider hook and choose the permitted project. Never expose this
API to a room, a browser transport, or an untrusted repository configuration.

1. The adapter verifies the provider event and compares the canonical working
   directory to the configured absolute project directory. Reject mismatches.
   Read only bounded hook input and discard every unrelated field immediately.
2. Call `await recordSession({ project, provider, sessionId, event, observedAt })`
   from `scripts/pigeon-session-catalog.mjs`. Allowed providers: `codex`,
   `claude`, `agy`. IDs are 1–128 ASCII letters, digits, underscores or hyphens.
   Events: `start`, `active`, `idle`, `end`. Supply a trustworthy observed time
   in Unix milliseconds when available, otherwise local receipt time is used.
   False means a duplicate start, out-of-order event or closed identity.
3. Only after local sharing policy checks, query
   `await selectSession({ project, provider })`. Omit provider only to search
   across providers. Missing, ambiguous or stale records return null. Errors
   must stop consultation, not fall back to a guessed session. A match returns
   provider, opaque sessionKey, active/idle state and observedAt. Never send
   the key to peers. Presence is neither agent context nor authorization to
   access the session, answer questions, or publish information.

Freshness is 15 minutes since last evidence, not a room lifetime. Hooks without
heartbeats can go stale while an agent is still running. Ended entries cannot
reopen until their tombstone expires. Receipt-time-only hooks cannot prove
event origin or distinguish every replay by the local account. No transcript,
credential store or provider session directory is read. Real project identity
includes filesystem device and inode. A per-install salt scopes opaque digests.

The private home directory `~/.pigeon-sessions` stores at most 512 records,
pruned after 24 hours on next access. POSIX ownership and mode are checked;
Windows relies on the user profile ACL. A crashed writer may leave a
`writer.lock` directory. Stop hooks and readers before removing that empty
directory. No automatic lock breaking. Clearing the catalog also clears replay
protection. Test against a temporary home with
`node --test scripts/tests/pigeon-session-catalog.test.mjs`.

## Local session CLI

From the Pigeon checkout, set the scope to the canonical directory the owner
configured for hooks. For example, in a POSIX shell:

```sh
export PIGEON_SESSION_PROJECT="$(cd /path/to/your/project && pwd -P)"
node scripts/pigeon-sessions.mjs list
node scripts/pigeon-sessions.mjs find --provider codex
node scripts/pigeon-sessions.mjs inspect --id "opaque-id"
```

Replace `opaque-id` with the complete 64-character `sessionKey` from
`list`. Alternatively pass `--project` with a canonical absolute directory;
it cannot override the pinned environment variable. Each command accepts
`--provider codex|claude|agy`. Output is JSON:

- `list`: `{"sessions":[...]}`, up to 32 newest fresh records, ties by key.
- `find`: `{"session":...}` or `{"session":null}` unless exactly one matches.
- `inspect` (alias `enter`): same output for an exact in-scope key only.
  Neither attaches to a process, resumes a thread, nor reads its contents.

Invalid commands and catalog failures return a generic JSON error on stderr
and a nonzero exit. The environment setting is an owner convenience, not a
sandbox. Never give remote users or models access to a shell, environment or
arbitrary argument lists. For a tool integration call `listSessions`,
`selectSession` or `inspectSession` directly with an owner-pinned scope.
