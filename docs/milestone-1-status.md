# Milestone 1 acceptance ledger

This is an acceptance checklist, not a release declaration. [PR #21](https://github.com/moneytosms/pigeon/pull/21)
merged the milestone code into `main` on 2026-12-13 and closed no issue. Baseline
`10297a8` (main) passed the [Checks run](https://github.com/moneytosms/pigeon/actions/runs/49106604380)
with Ubuntu and macOS CLI/workspace checks, Ubuntu second-user socket denial,
same-machine loopback and Chromium fixtures. The [candidate package run](https://github.com/moneytosms/pigeon/actions/runs/49159753382)
on the same revision covered install, launch, upgrade and removal on Ubuntu and
Apple silicon macOS, and checked Windows preview packaging only. Its artifact
archives have these SHA-256 digests:

- `pigeon-v0.9.0-candidate-ubuntu-24.04`: `9b833aae87cc3f07f63c37ed4fc7e139b94019b21dea7e9b6fd65d825d176536`
- `pigeon-v0.9.0-candidate-macos-15`: `42745f7fe98b696652860086a8533c8bb2b7eac1603d55997407180c98ca4c52`
- `pigeon-v0.9.0-candidate-windows-2025`: `cae9eb563eae79121311d48d62c8c6d604ff8e8de42ae363069e12fab75f389e`

These results apply to that baseline, not every later revision. Record the
exact new run and archive hashes before relying on them. No CI fixture
substitutes for the two-network trial.

| Issue | Already implemented or exercised | Still needed before closing |
| --- | --- | --- |
| #2 Local API | Private owner socket, persisted timeline, events, provider interface, synthetic provider; restart and second-user socket denial passed at `10297a8` | Closed |
| #3 Desktop daemon shell | Packaged shell starts owner daemon; CLI and owner web share live notes | Native window to CLI send/tail and disconnect recovery |
| #4 Claude Code | Adapter, readiness and session hooks; synthetic process tests | Signed-in project answer and private session/cancellation checks |
| #5 Codex | Adapter, readiness and scoped metadata; synthetic process tests | Same live checks, without assuming Astra is available |
| #6 OpenCode | OAuth readiness and recent-session listing in the guarded adapter | Signed-in answer and private query; current session labels report Recent, not a verified running signal |
| #7 Antigravity | Approval-only adapter with strict deny policy, synthetic protocol tests | Signed-in answer and metadata checks with a supported configuration |
| #8 Named Iroh rooms | Shared wire format, identity and approval; same-machine transport checks | Native room invitations across two independent networks |
| #9 Chat UI | Shared timeline and keyboard picker; narrow/wide evidence capture in the workspace test | Review exact-head captures and validate the full named-room flow |
| #10 Onboarding | Name, create/share, paste-to-join and approval without room-type selection | Clean installs on two machines; browser links open the browser guest, not a native handoff |
| #11 Private dashboard | Provider cards, sessions, private queries and cancellation | Run across all signed-in providers and compare advertised capabilities |
| #12 Group rooms | Three-peer transport and ten-member catch-up fixtures | Three-device field exercise with the host going offline |
| #13 Teammate asks | Private review queue, decline receipt and approved answer routing | Edited real project answer, decline and failure across separate networks with private draft verification |
| #14 Trusted auto-reply | Scope, pause, quota, logging and synthetic secret tests | Enable only after a real adapter proves enforceable isolation; all four remain approval-only |
| #15 Lean CLI and TUI | JSON interfaces and real pseudo-terminal smoke test | Exact-commit restart check and teammate flow on the lean field device |
| #16 Owner web | Same UI over an opt-in loopback lease; authorization and revoke checks | Launch via the installed browser opener on the field devices |
| #17 Browser guest | Shared protocol, stripped invite fragment, host approval and guest-only controls | Real browser-to-native join on a separate network with the static guest site available |
| #18 Installers | Unsigned Ubuntu and Apple silicon macOS packages passed install/launch/upgrade/removal at `10297a8`, hashes above; Windows preview only | Clean-machine install on the field devices and retained shared room identity; cleared field candidates are not public releases |
| #19 Retire previews | Owner workspace is the default. The browser tab and server rooms, Node relay and companion bridge, Node session hooks, private review preview and their docs and CI jobs are removed; the browser guest and owner web replace them | Confirm the browser guest and owner web in the field trial, since the old browser rooms are no longer a fallback |
| #20 Field trial | Redacted checklist and exact installer preflight | Run and record the [full trial](milestone-1-field-test.md), with no tokens or transcripts |

The safest next field run is two clean, disposable profiles: desktop on
one connection, lean on another. Start with named chat and a single
approval-only Codex question before testing other providers or group rooms.
A failed or unavailable provider is a result, not a reason to disable
isolation or approve access to an active project.
