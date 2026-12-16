# What works in the v0.9 candidate?

This is a **source preview**, not a production release. Start with the [teammate journey](teammate-flow.md) or [the candidate](../README.md#try-the-candidate). The [specification](../SPEC.md#10-implementation-plan-and-acceptance-gates) describes the target, not what has passed. No complete milestone is signed off.

## Which build do I need?

| Surface | Entry point | What to expect |
| --- | --- | --- |
| Owner web | [`pnpm web`](../README.md#build-from-source) | Your own daemon's rooms in a local browser window, opt-in and loopback only. Ctrl+C revokes it. |
| Browser on one computer | [`pnpm room:human`](live-room-preview.md) | Tab room uses WebRTC. Server room uses an in-memory encrypted queue. Neither is a public service. |
| Host-device browser room | [Separate relay build](browser-relay.md) | The host admits guests, reads and forwards their messages, and must stay online. No shared endpoint is configured. |
| Local CLI | [`pigeon demo`, `local`, `history`](local-cli.md) | One writer. Local history is readable on disk. A Unix snapshot can open as a [read-only native view](../apps/desktop/src-tauri/README.md#open-one-channel-from-a-local-preview). |
| Terminal chat | [`chat host` / `chat join`](human-chat.md) | Two Unix terminals. Add `--tui` for a keyboard interface. Local file invites differ from local desktop codes. |
| Native window | [Tauri build and pairing](../apps/desktop/src-tauri/README.md) | Linux and macOS open the owner workspace by default. Paired builds need `--paired` and use in-memory sessions. Ctrl+backtick opens the configured external or embedded terminal. [Windows](windows-pairing.md) has no file-based chat or snapshot support. |
| Native device relay | [`--relay HTTPS_ORIGIN`](human-chat.md#opt-in-two-devices-via-an-approved-iroh-relay) | Two participants use the same approved Iroh relay. It does not accept browser invites. |
| Agent watch | [`pigeon watch`](watch.md) | Private to you. Agents report through their own hook settings, which you merge yourself. Codex reports finished turns only. |
| Board and usage | [`pigeon board`, `pigeon usage on`](lean.md) | Private to you. Team boards share counts per room only when you pick goals, between builds on room protocol 3 or later. |
| Answering on its own | [`pigeon autonomy`](pigeon-permissions.md#letting-your-pigeon-answer-on-its-own) | Rooms start at `ask`. `draft` and `auto` are opt-in, and auto also needs a cleared provider. Not yet field-tested with real teammates. |
| Teammate questions | [Local companion](local-companion.md) | Named peers, consent before inference, private draft and attributed reply; three-browser test uses a provider stand-in. |
| Background status | [Permissions and session tools](pigeon-permissions.md) | Opt-in scoped activity and recorded check counts, separate authorization for fixed follow-up. |
| Provider readiness | [Setup matrix](providers.md) | Known CLI files can be checked. Only selected versions have optional login checks. No verified live model or tool access. |
| Private review | [Review check counts](consultation-preview.md) | Manual example or local test totals, one approval, private result. Not a live worker consultation. |

## What remains before release?

| Gate | Current evidence | Still required |
| --- | --- | --- |
| M0 · Feasibility | Isolated direct and relay tests. Provider contract tests use stand-ins. | Independent networks and real provider restrictions without interrupting a running worker. |
| M1 · Human chat | Signed admission, receipts, retry and local persistence tested in bounded paths. | A three-machine run with durable identity, channels, mentions, reconnect, expiry, search and deletion. |
| M2 · Desktop | Real Linux paired-window exercise and separate browser interaction tests. | Installed multi-device chat, reconnect, notifications, local health, screen-reader and scaling checks across platforms. |
| M3 · Read-only replies | Setup guidance and local login diagnostics. | Scoped sources, verified containment, fresh evidence and real authenticated replies. |
| M4 · Consultation | Owner approval, cancellation and local evaluation of check totals. | A separately isolated worker consultation, budget enforcement and evidence that the original session is unchanged. |
| M5 · Distribution | Disposable [installer checks](preview-install.md), browser journeys and local stress runs. | Candidate-specific clean installation, upgrades, rollback, signing, security review and a three-person field trial. |

See the [v0.9 release gates](release-0.9.md), [platform and provider checklist](parity-checklist.md) and [verification commands](verification.md). Record the revision, package hash and actual environment for each outcome. Never include real credentials, invitation text or raw conversations.
