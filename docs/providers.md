# Provider readiness

**No representative is enabled.** Human chat works without a provider.
In **Settings → My pigeon → Provider setup guide**, select your CLI for
instructions. Sign in only in the vendor's own interface. Pigeon never
asks for a key, token or pasted output. A local login does not authorize
automated use, prove that an account is active, or permit a worker read.

## v0.9 setup matrix

The source-checkout diagnostic runs on Linux and macOS with Node 24.
All account and execution tests against live providers are **unverified**.
Windows can display the guide but the diagnostic refuses to launch a CLI.

| Route | Optional owner action outside Pigeon | What Pigeon can test without a model |
| --- | --- | --- |
| Codex | `codex login` | Local version and `login status`; only a reported ChatGPT login counts |
| [Claude Code](https://code.claude.com/docs/en/cli-reference) | `claude auth login` | Local version and `auth status`; only a reported `claude.ai` login counts |
| [Antigravity](https://antigravity.google/docs/changelog/) | `agy login` (1.5.28+) | Local version and `login --status`; exit status only, no billing or account inference |
| [OpenCode](https://opencode.ai/docs/cli/commands/) | Manage accounts in OpenCode | File preflight only. `opencode auth list` is a private inventory, not proof of an active login |
| [17 ACP agents](acp-agents.md) (Gemini CLI, Qwen Code, goose, Copilot, Cursor and more) | Sign in with the agent's own command; turn it on with `PIGEON_ACP_AGENTS` | Off by default. When on: `--version` only. No login check. Any other executable is still refused |

Native **file preflight** requires the canonical path to a trusted native
executable named exactly `codex`, `claude`, `agy` or `opencode`. It checks
the file without running it. Replace both the route and example path:

```sh
node scripts/provider-status.mjs opencode --executable /absolute/path/to/opencode --preflight
```

A matching file reports `native_candidate` and `not_checked` (exit 2).
No automatic scan, PATH lookup, credential import or CLI installation occurs.
A separate opt-in status check can launch the chosen CLI. This is not a web,
room, plugin, agent or IPC operation. Never execute a file sent by a peer.

<a id="check-a-local-codex-login-optional"></a>

## Check an existing login (optional)

Run just the command for **your** installation. A route by itself is inert.
Only the explicit flag below allows a supported CLI to check its own login.
Use verified native binaries. Do not replace the path with a shell alias.

```sh
node scripts/provider-status.mjs codex
node scripts/provider-status.mjs codex --executable /absolute/path/to/codex --check-existing-login
node scripts/provider-status.mjs claude --executable /absolute/path/to/claude --check-existing-login
node scripts/provider-status.mjs agy --executable /absolute/path/to/agy --check-existing-login
```

- `not_checked` (exit 2): no provider process ran.
- `login_reported` (exit 0): The CLI reported a login. This
  does **not** verify token validity, quota, cloud connectivity, tool
  restrictions, or permission to run any job. `representative` remains
  `blocked` even on success.
- `sign_in_required` (exit 1): use the vendor's own sign-in
  interface outside Pigeon if you want to sign in. Recheck manually.
- `unsupported`, `unavailable` or `unknown` (exit 1): no positive result.
  Check the path, platform, version or normal provider login outside Pigeon.
  The Claude and Codex parsers reject API-key login. Antigravity reports only an exit status, not the type of account. Do not post raw provider output in issues.

The diagnostic verifies an absolute non-symlink path and native executable
header, rejects untrusted ownership and writable permissions, and rechecks
file metadata. Shell shims and npm launcher scripts are not supported.
These checks cannot authenticate a publisher or protect a compromised OS.
Use only the official CLI; **never downgrade** to match a test fixture.

It runs fixed `--version` and then, only on a recognized version,
the fixed status command above without a shell. Each check gets a private working directory,
closed stdin, a four-second deadline and bounded output. The version command
gets a temporary home. The status command gets the local owner's normal home
and a minimal environment, not inherited API keys, project-specific settings
or a custom profile directory. This may differ from the profile in your shell.
Pigeon does not read credential files, issue login or inference requests,
or save raw command output. The selected CLI controls its configuration, local
auth access, side effects and network behavior. The diagnostic is **not** an
OS sandbox, signing check, or supported representative execution path.

Status parser references: the [official CLI reference](https://developers.openai.com/codex/cli/reference/)
and upstream login handlers for [0.170.0](https://github.com/openai/codex/blob/rust-v0.170.0/codex-rs/cli/src/login.rs)
and [0.172.0-alpha.2](https://github.com/openai/codex/blob/rust-v0.172.0-alpha.2/codex-rs/cli/src/login.rs).
For Claude Code, the fixture expects the [documented status contract](https://code.claude.com/docs/en/cli-reference)
at 2.1.318 with flat JSON, an explicit `loggedIn` boolean, matching
`authMethod` and consistent process exit. For Antigravity, the fixture
requires [1.5.28](https://antigravity.google/docs/changelog/) and its documented
exit code convention. Recognized version banners are deliberately narrow;
other packaging or output may yield an unknown result. Other versions stop after the
version probe. These pins document parser compatibility, **not** real-account
validation. Run `node --test scripts/tests/provider-status.test.mjs` with a C
compiler to exercise a temporary native fixture only. The synthetic tests
do not need any login, actual provider CLI or worker data.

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
