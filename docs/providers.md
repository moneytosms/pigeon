# Provider readiness

**No representative is enabled.** A separate, owner-initiated terminal
diagnostic can ask a supported Codex CLI about its existing local login.
It does not start an agent, discover sessions, submit evidence or grant
execution. Human chat stays independent. No Pigeon API key is required or
accepted. Never paste credentials into Pigeon.

| Candidate | Linux | macOS | Observation or consultation |
| --- | --- | --- | --- |
| Codex | Not verified | Not verified | Off |
| Claude Code | Not verified | Not verified | Off |
| Antigravity | Not verified | Not verified | Off |
| OpenCode | Not verified | Not verified | Off |

Other platforms, unknown adapters and unknown capabilities are unsupported.
The names above identify test candidates, not an endorsement or a compatibility
claim. A successful workspace build on either OS does not change this matrix.

## Check a local Codex login (optional)

Use Node 24 on Linux or macOS. This is a trusted local terminal action, not a
web, room, plugin or provider tool. Run only against a native Codex executable
you have independently installed and verified. Do **not** use a binary sent
by a peer. The first command only shows the inactive default. The second
explicitly runs a check; replace the example path with the canonical full
path of the installed native binary named `codex`.

```sh
node scripts/provider-status.mjs codex
node scripts/provider-status.mjs codex --executable /absolute/path/to/codex --check-existing-login
```

- `not_checked` (exit 2): no provider process ran.
- `login_reported` (exit 0): Codex reported an existing ChatGPT login. This
  does **not** verify token validity, quota, cloud connectivity, tool
  restrictions, or permission to run any job. `representative` remains
  `blocked` even on success.
- `sign_in_required` (exit 1): use the provider's own trusted `codex login`
  interface outside Pigeon if you want to sign in. Recheck manually.
- `unsupported`, `unavailable` or `unknown` (exit 1): no positive result.
  Check the path, platform, version or normal provider login outside Pigeon.
  An API key, token login, diagnostic noise or changed output never counts
  as a successful ChatGPT login. Do not post raw provider output in issues.

The diagnostic verifies an absolute non-symlink path and native executable
header, rejects untrusted ownership and writable permissions, and rechecks
file metadata. Shell shims and npm launcher scripts are not supported.
These checks cannot authenticate a publisher or protect a compromised OS.
Use only the official CLI; **never downgrade** to match a test fixture.

It runs fixed `--version` and then, only on a recognized version,
`login status` without a shell. Each check gets a private working directory,
closed stdin, a four-second deadline and bounded output. The version command
gets a temporary home. The status command gets the local owner's normal home
and a minimal environment, not inherited API keys, project-specific settings
or a custom `CODEX_HOME`. This may differ from the profile in your shell.
Pigeon does not read credential files, issue login or inference requests,
or save raw command output. Codex itself controls its configuration, local
auth access, side effects and network behavior. The diagnostic is **not** an
OS sandbox, signing check, or supported representative execution path.

Status parser references: the [official CLI reference](https://developers.openai.com/codex/cli/reference/)
and upstream login handlers for [0.170.0](https://github.com/openai/codex/blob/rust-v0.170.0/codex-rs/cli/src/login.rs)
and [0.172.0-alpha.2](https://github.com/openai/codex/blob/rust-v0.172.0-alpha.2/codex-rs/cli/src/login.rs).
Only those status contracts are recognized. Other versions stop after the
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
