# Milestone 1 acceptance ledger

This is an acceptance checklist, not a release declaration. [PR #21](https://github.com/moneytosms/pigeon/pull/21)
merged the milestone code into `main` on 2026-12-13; later PRs (#43 to #122) added
the agent watch, board, usage, autonomy and desktop pages. Revision `24fc093`
(main, 2026-12-16) passed the [Checks run](https://github.com/moneytosms/pigeon/actions/runs/49893696154)
with Ubuntu and macOS CLI, keychain, loopback and workspace checks and Chromium
fixtures. The same tree (PR #122 head `55e053a`) passed a [Release dry run](https://github.com/moneytosms/pigeon/actions/runs/49888409859)
that built, installed, launched, upgraded and removed lean and desktop packages
on Linux x64 and arm64 and macOS Apple silicon and Intel, unsigned (no Apple
secrets were set). The [candidate package run](https://github.com/moneytosms/pigeon/actions/runs/49888409935)
on that tree produced these artifact archive digests:

- `pigeon-v0.9.0-candidate-ubuntu-24.04`: `44ce079edbab589745e1a5965fedcfa573350cafa9bc5516c914a80326083266`
- `pigeon-v0.9.0-candidate-macos-15`: `fb5798efcffe1a7f559bc715cf0100ad6cf98723f2e8b71bd71f46ab3205b910`
- `pigeon-v0.9.0-candidate-windows-2025`: `0d72af724eb31214d01cdedbaf41999249e9ac14c19ad4a7847c2c6285749291`

These results apply to that revision, not every later one. Record the
exact new run and archive hashes before relying on them. No CI fixture
substitutes for the two-network trial.

| Issue | Already implemented or exercised | Still needed before closing |
| --- | --- | --- |
| #2 Local API | Private owner socket, persisted timeline, events, provider interface, synthetic provider; restart and second-user socket denial passed at `10297a8` | Closed |
| #3 Desktop daemon shell | Packaged shell starts owner daemon; CLI and owner web share live notes | Closed 2026-12-24: published v0.9.0 desktop on macOS, isolated profile. Window to CLI, CLI to window, daemon stop and recovery all seen |
| #4 Claude Code | Adapter, readiness and session hooks; synthetic process tests | Signed-in project answer and private session/cancellation checks |
| #5 Codex | Adapter, readiness and scoped metadata; synthetic process tests | Same live checks, without assuming Astra is available |
| #6 OpenCode | OAuth readiness and recent-session listing in the guarded adapter | Signed-in answer and private query; current session labels report Recent, not a verified running signal |
| #7 Antigravity | Approval-only adapter with strict deny policy, synthetic protocol tests | Signed-in answer and metadata checks with a supported configuration |
| #8 Named Iroh rooms | Shared wire format, identity and approval; same-machine transport checks | Native room invitations across two independent networks |
| #9 Chat UI | Shared timeline and keyboard picker; narrow/wide evidence capture in the workspace test | Closed 2026-12-24: v0.9.0 captures reviewed at both widths |
| #10 Onboarding | Name, create/share, paste-to-join and approval without room-type selection | Clean installs on two machines; browser links open the browser guest, not a native handoff |
| #11 Private dashboard | Provider cards, sessions, private queries and cancellation; Agents, Board and Usage pages with local agent watch | Run across all signed-in providers and compare advertised capabilities |
| #12 Group rooms | Three-peer transport and ten-member catch-up fixtures | Three-device field exercise with the host going offline |
| #13 Teammate asks | Private review queue, decline receipt and approved answer routing | Edited real project answer, decline and failure across separate networks with private draft verification |
| #14 Trusted auto-reply | Scope, pause, quota, logging and synthetic secret tests; per-room `ask`, `draft` and `auto` levels with owner rules, fixed checks and per-provider clearance | Clear a provider for `auto` only after a live run proves enforceable isolation; until then every provider stays approval-only |
| #15 Lean CLI and TUI | JSON interfaces and real pseudo-terminal smoke test | Closed 2026-12-24: three isolated lean profiles on one Mac over public relays joined by link, chatted, answered an ask with the test provider and kept history across a restart. Separate devices stay under #20 |
| #16 Owner web | Same UI over an opt-in loopback lease; authorization and revoke checks | Launch via the installed browser opener on the field devices |
| #17 Browser guest | Shared protocol, stripped invite fragment, host approval and guest-only controls | Real browser-to-native join on a separate network with the static guest site available |
| #18 Installers | Unsigned Ubuntu and Apple silicon macOS packages passed install/launch/upgrade/removal at `10297a8`, hashes above; Windows preview only | Closed 2026-12-24: v0.9.0 passed install, launch, upgrade and removal on four clean runners, and the public one-line install, upgrade and uninstall ran on macOS. Field devices stay under #20 |
| #19 Retire previews | Owner workspace is the default. The browser tab and server rooms, Node relay and companion bridge, Node session hooks, private review preview and their docs and CI jobs are removed; the browser guest and owner web replace them | Confirm the browser guest and owner web in the field trial, since the old browser rooms are no longer a fallback |
| #20 Field trial | Redacted checklist and exact installer preflight | Run and record the [full trial](milestone-1-field-test.md), with no tokens or transcripts |

The safest next field run is two clean, disposable profiles: desktop on
one connection, lean on another. Start with named chat and a single
approval-only Codex question before testing other providers or group rooms.
A failed or unavailable provider is a result, not a reason to disable
isolation or approve access to an active project.
