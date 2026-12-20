# Provider readiness

**No representative is enabled.** Human chat works without a provider.
In **Settings > Providers** (or `pigeon providers`), see your CLIs and their
sign-in commands. Sign in only in the vendor's own interface. Pigeon never
asks for a key, token or pasted output. A local login does not authorize
automated use, prove that an account is active, or permit a worker read.

## Check what is installed

Run `pigeon providers`, or open **Settings > Providers** in the app. It lists
each supported CLI it finds, whether it reports a login, and the command to
sign in through the provider's own app. It never asks for a key.

| Route | Sign in outside Pigeon |
| --- | --- |
| Codex | `codex login` |
| [Claude Code](https://code.claude.com/docs/en/cli-reference) | `claude auth login` |
| [Antigravity](https://antigravity.google/docs/changelog/) | `agy login` (1.5.28+) |
| [OpenCode](https://opencode.ai/docs/cli/commands/) | Manage accounts in OpenCode |
| [17 ACP agents](acp-agents.md) (Gemini CLI, Qwen Code, goose, Copilot, Cursor and more) | The agent's own command; turn it on with `PIGEON_ACP_AGENTS` |

A reported login does **not** verify token validity, quota, tool restrictions
or permission to run any job. All account and execution tests against live
providers are **unverified** until recorded as described below. The daemon's
adapters and their limits are in
[adapter-limits.md](../crates/daemon/src/provider/adapter-limits.md).

## Check the current boundary

Run `cargo test --locked -p pigeon-policy` from the repository root. The
[readiness tests](../crates/policy/tests/readiness.rs) use invented local facts.
They check candidate and operation combinations, including a reported login,
failed isolation, missing installation, and explicit local review. No CLI, real
account, shell, network, or project contents are needed by the tests.

[`readiness::status`](../crates/policy/src/readiness.rs) always returns a
blocking reason. The default is **not checked**, not “signed out.” An owner can
acknowledge one local review, not grant execution. The review is consumed on
assessment, expires at 60 seconds, and does not transfer across changes to the
owner, room, channel, epoch, project, provider, requested operation, observation,
or settings revision. A future caller must derive these facts locally, advance
the revision on any change (including account or binary changes), and discard
the review on suspend, pause, revocation, or restart. Never accept them from a
room, model, or untrusted webview. This library is not an OS verifier or UI.
The separate `authorize_provider()` check unconditionally denies execution.

## Evidence required before a future adapter can ship

Record a separate result for each **OS build, architecture, adapter version,
provider version, authentication method, and operation**. Mark each row
`pass`, `fail`, or `not tested`, with date, reviewer, sanitized fixture ID and
observed result. A missing result is a block. Do not put account identifiers,
credentials, private paths, raw prompts, transcripts, or invitation data in a
report. Use synthetic projects, controlled fixtures and no credentials in CI.
A later real-account check requires owner opt-in and the provider's supported
login flow on that device. Do not copy login data or use a personal worker as a
test fixture.

### Platform evidence

- **Linux:** Record distro, kernel, architecture, selected confinement backend,
  and the effective policy of the actual process and children. With a disposable
  fixture, verify that unrelated file reads, workspace writes, inherited handles,
  host service sockets, and unapproved egress are denied. Confirm failure to
  apply any required restriction prevents startup. Verify the supported login
  mechanism still works inside the boundary without broad home-directory access.
- **macOS:** Record OS build, architecture, signed helper identity, and effective
  entitlements for the packaged build and its children. Verify private storage,
  scoped access, credential separation and the same denials as Linux. Check the
  denied-permission path as well as normal launch. A development build, a parent
  app's entitlements or notarization alone is not evidence of child confinement.
- **Both:** Check loss of the secure store, missing or changed executable,
  unsupported CLI version, and logout. All must return to human-only chat.
  Recheck the exact packaged artifact after upgrades. If account access and
  isolation cannot coexist, leave that combination off.

### Operation evidence

1. **Representative:** Establish supported headless use and its terms. Record
   the least privilege contract with a harmless typed fixture. Reject unknown
   arguments, tools, filesystem and terminal capabilities, plugins, and
   inherited project configuration. Confirm ordinary chat remains responsive
   during failure, timeout and cancellation. Verify bounds and that only the
   Pigeon-owned job is stopped.
2. **Read-only evidence:** Verify opt-in scope with two rooms and two unrelated
   synthetic projects. Reject cross-room requests, unapproved roots and unsafe
   path aliases. Distinguish recorded history from observed live state. Check a
   planted synthetic private marker never appears in any outbound data or log.
   Verify human review is required when disclosure is uncertain.
3. **Isolated consultation:** Independently verify snapshot isolation and a
   fresh owner decision for the precise request. Compare the original fixture
   worker's history, process state and project contents before and after the
   test, accounting for its own expected activity. Verify that late results
   after pause, consent withdrawal, or room expiry are discarded. A fork or
   read-only label is not sufficient proof.
4. **Release:** Require independent review of containment and disclosure,
   platform-specific test evidence, and a bounded rollback plan. Only a
   separately reviewed implementation can change the hard deny. A checklist,
   owner click, or a provider's self-report cannot enable anything.
