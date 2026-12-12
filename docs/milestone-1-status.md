# Milestone 1 acceptance ledger

This is a review checklist, not a release declaration. The [draft pull
request](https://github.com/moneytosms/pigeon/pull/21) has not merged. Installer
CI at `89557ee` passed on Linux and macOS arm64. That same revision had an
Ubuntu restart failure in the real CLI smoke test. New regressions and
field-preflight code must get their own exact-commit CI before replacing
that evidence. No local fixture stands in for the two-network trial.

| Issue | Already implemented or exercised | Still needed before closing |
| --- | --- | --- |
| #2 Local API | Private owner socket, persisted timeline, events, provider interface, synthetic provider | Green stop/restart CI and the new Ubuntu second-user check |
| #3 Desktop daemon shell | Packaged shell starts owner daemon; CLI and owner web share live notes | Native window to CLI send/tail and disconnect recovery |
| #4 Claude Code | Adapter, readiness and session hooks; synthetic process tests | Signed-in project answer and private session/cancellation checks |
| #5 Codex | Adapter, readiness and scoped metadata; synthetic process tests | Same live checks, without assuming Astra is available |
| #6 OpenCode | OAuth readiness and recent-session listing in the guarded adapter | Signed-in answer; confirm history and supported session signals |
| #7 Antigravity | Approval-only adapter with strict deny policy, synthetic protocol tests | Signed-in answer and metadata checks with a supported configuration |
| #8 Named Iroh rooms | Shared wire format, identity and approval; same-machine transport checks | Native room invitations across two independent networks |
| #9 Chat UI | Shared timeline and keyboard picker; narrow/wide evidence capture in the workspace test | Attach/review screenshots from the exact draft check |
| #10 Onboarding | Name, create/share, join and approval UI without room-type selection | Demonstrate from clean installs on two machines |
| #11 Private dashboard | Provider cards, sessions, private queries and cancellation | Run across all signed-in providers and compare advertised capabilities |
| #12 Group rooms | Three-peer transport and ten-member catch-up fixtures | Three-device field exercise with the host going offline |
| #13 Teammate asks | Private review queue, decline receipt and approved answer routing | Real project answers after recipient approval across networks |
| #14 Trusted auto-reply | Scope, pause, quota, logging and synthetic secret tests | A real provider with verified isolation. The four approval-only adapters must remain approval-only |
| #15 Lean CLI and TUI | JSON interfaces and real pseudo-terminal smoke test | Exact-commit restart check and teammate flow on the lean field device |
| #16 Owner web | Same UI over an opt-in loopback lease; authorization and revoke checks | Launch via the installed browser opener on the field devices |
| #17 Browser guest | Shared protocol, stripped invite fragment, host approval and guest-only controls | Real browser-to-native join on a separate network with the static guest site available |
| #18 Installers | Verified unsigned Linux and macOS install/launch/upgrade/uninstall on the previous candidate | Verify the exact new artifacts and retained shared room identity; cleared field candidates are not public releases |
| #19 Retire previews | Owner workspace is the default and its run paths are documented | Keep legacy test lanes until web and guest replacements have passed |
| #20 Field trial | Redacted checklist and exact installer preflight | Run and record the [full trial](milestone-1-field-test.md), with no tokens or transcripts |

The safest next field run is two clean, disposable profiles: desktop on
one connection, lean on another. Start with named chat and a single
approval-only Codex question before testing other providers or group rooms.
A failed or unavailable provider is a result, not a reason to disable
isolation or approve access to an active project.
