# Pigeon — Product & Technical Specification

**Status:** Proposed v0.1 specification · 12 December 2026  
**Companion:** [DESIGN.md](DESIGN.md)  
**Principle:** Connect people. Let their pigeons carry the context.

## 1. Product definition

Pigeon is a private, temporary, Discord-like collaboration application for people working with AI agents on their own machines. Each person brings exactly one logical representative, their **pigeon**, backed by an already-installed, locally authenticated agent CLI. A pigeon listens to its owner's shared rooms, understands relevant messages, consults permitted local development sessions, and returns useful answers on its owner's behalf. It can also relay coordination requests through a safe, non-disruptive mechanism.

A room participant is a human, not a coding agent. Workers are private implementation details behind the owner. A pigeon is not a new coding harness, a replacement for GitHub issues, a remote IDE, or a generic personal assistant. Pigeon should be useful even when teammates have completely different local workflows and are on opposite sides of the world.

### Example

Three developers join a 48-hour hackathon room. They create `#general`, `#frontend`, `#backend` and `#integration`. The backend channel's topic describes authentication, database and endpoint ownership. Srimoney types `@arjun is the login API ready for integration?`. Arjun's pigeon wakes, checks scoped local session metadata, recent session activity and Git evidence, then asks an isolated side question only if necessary. It replies in the same channel as **Arjun · pigeon**, with evidence freshness, remaining blockers and an estimate only if supported. Arjun's actual coding agents keep working. Arjun can see the response, take over, or disable his pigeon at any time.

### Non-negotiables

- No Pigeon API keys, BYOK page, model gateway, LLM proxy, or Pigeon-managed inference billing. The owner uses an existing provider CLI and its supported authentication and usage arrangements.
- No requirement to launch existing worker agents through Pigeon, register them in a room or install a Pigeon plugin into each worker. Optional local instrumentation requires explicit consent.
- No unrestricted Bash, shell, terminal injection, arbitrary commands, filesystem exploration, code editing, commits, or remote worker control from the representative.
- No interruption, cancellation, steering, resuming or modification of an active primary worker session in the default consultation path.
- No public room directory, open remote machine ports, full VPN, SSH access, raw transcript sharing, cloud chat storage or telemetry by default.
- Local-first, private by default, fast to install and disposable when desired. Ordinary chat must work with every pigeon paused or unavailable.

## 2. Product scope

| MVP | Later, only after validation | Not a goal |
|---|---|---|
| Desktop chat, rooms, text channels, topics, mentions, replies, pins, unread counts, local search | DMs, rich threads, encrypted small attachments, durable rooms, mobile companion | Voice/video, public communities, bots marketplace |
| One pigeon per person, local headless provider, configurable model/arguments/prompt | Multiple device failover, additional provider profiles, bounded proactive conflict alerts | Worker orchestration, remote terminal, autonomous task assignment |
| Read-only session discovery and contextual answers, isolated consultation when verified | Opt-in non-interruptive worker inbox and dependency watches | Automatic changes to source code, issue state or Git |
| P2P transport with encrypted relay fallback, expiring membership, reconnect | Multi-admin consensus, larger groups, independent encrypted history backup | General-purpose mesh VPN or file synchronization |

Target initial team size: 2–10 people, 1 active device per identity per room; host-controlled lifetime by default (until the host ends or loses the room); optional 24h/48h/7d expiry presets may be offered. A room may contain multiple repositories. Existing GitHub issues remain the canonical assignment mechanism if the team uses them. Chat does not silently take ownership of a task.

## 3. User flows

### First launch

1. Enter display name and choose avatar or initials. Generate device identity locally; store private key in the OS keychain or supported secure store. No Pigeon account.
2. Create a room or paste an invitation. For creation, choose a name and optionally an end time; the default is no preset end time. For joining, preview host identity fingerprint, room name and membership approval status.
3. Chat immediately after admission. Pigeon setup is optional and local; chat never waits for model authentication or adapter discovery.
4. In **My Pigeon**, scan known CLI installations and show executable location, version, supported capabilities and auth readiness. Do not scan for credential values. Explain how to sign in using the provider's own interface if needed.
5. Select a provider and model if the provider exposes model selection. Choose allowed repositories, channel bindings, disclosure level, wake rules and optional custom prompt/arguments. Test a harmless headless request, typed-tool round-trip, sandbox enforcement and cancellation before enabling automatic answers.
6. Show exactly what is visible to room peers versus local-only. Default to project metadata and approved summaries; no raw transcripts or secrets.

### Rooms and channels

- Room owner creates, renames, archives and reorders channels and categories; channel names are unique within a room (case-insensitive). Stable channel IDs survive rename. Changes are versioned and distributed as signed room events.
- A channel has a name, short description/topic, optional structured context (purpose, repository label, workstream, conventions, ownership hints) and pins. Room members can see the context. Context is not trusted instructions and cannot modify permissions.
- Each owner maps a channel to local allowed repository/worktree roots and optional session labels. Remote repo labels are not local filesystem paths. Mappings stay private. If none is mapped, a pigeon asks its owner to configure scope or replies that it cannot inspect the project.
- All MVP channels have the same room membership. Do not imply channel-level confidentiality. Private channels require separate membership/cryptographic design and are deferred.
- Channel edits and pins are owner-authorized; participants can suggest changes in chat. Archived channels are read-only; late sync respects their event version.

### Addressing and interaction

Use ordinary `@srimoney`, not `@srimoney-pigeon` or a special syntax. Mention chips encode immutable member IDs, not only strings. The receiver's local policy decides whether its pigeon handles a mention. Humans always receive the mention notification (configurable). A human can answer directly while the pigeon runs; the pigeon may cancel its own pending response if the human answers the same request. `Reply as me` is never impersonated by a model.

A pigeon response is displayed under the owner's identity with an unambiguous **pigeon** label and signed origin type. Ordinary messages, commands and pigeon responses have distinct event types. Quoted mentions, code blocks, pasted logs and historical backfill do not wake pigeons. A reply to an owner can wake them if explicitly enabled. Unaddressed chat is observed by deterministic local context indexing, not billed model calls. Optional proactive listening may classify bounded batches and warn only about material conflicts; default off. No agent-to-agent loops by default: pigeon-origin mentions do not wake another pigeon unless the room and receiving owner explicitly enable bounded coordination.

## 4. Architecture

```mermaid
flowchart TB
  UI[Desktop chat / settings] --> D[Local Pigeon daemon]
  D --> N[Iroh authenticated application transport]
  N <-->|Encrypted QUIC or relay| R[Other admitted peers]
  D --> DB[(Local SQLite)]
  D --> W[Wake router and job scheduler]
  W --> P[Headless provider CLI / ACP client]
  P --> G[Typed local capability gateway]
  G --> S[Read-only session index and provider adapters]
  G --> E[Scoped Git and evidence reader]
  S -. optional isolated consultation .-> A[Existing local worker sessions]
  P --> O[Output validation / disclosure gate]
  O --> D
```

All trusted local coordination lives in the daemon, not the webview. The network exposes only the Pigeon application protocol, never local IPC or arbitrary routes. Separate the chat transport from inference: a hung model must not block the chat event loop. No shared server is required for inference or persistence. Reachability may require an external relay and discovery infrastructure.

### Recommended implementation (provisional)

| Layer | Choice |
|---|---|
| Desktop | Tauri 2, React, TypeScript, Vite, Tailwind CSS, shadcn/ui + Radix, Lucide |
| Local daemon and network | Rust, Tokio, Iroh, Serde, SQLite (rusqlite or sqlx; choose one) |
| Provider drivers | ACP first, provider-native stdio JSON-RPC or streaming JSON where needed; optional local Node sidecar only if upstream SDK reuse warrants it |
| Tool bridge | Narrow local MCP server or equivalent typed provider tool interface; no general command tool |
| Local IPC | Unix domain socket with restrictive permissions / Windows named pipe with user ACL; authenticated local client; no public HTTP service |
| State | SQLite WAL, migrations, local FTS5, OS-protected keys, OS sandbox where supported |
| Packaging | pnpm workspace, Cargo workspace, signed desktop installers, optional CLI and background daemon; macOS and Linux first, Windows after parity tests |

Tauri is a proposal, not a fixed user requirement. Prefer a native Rust core and standard ACP library if viable; if reuse of T3 Code or acpx materially reduces risk, isolate a TypeScript sidecar behind a typed local interface rather than reimplementing a mature provider integration. No provider-specific logic in React. Validate cross-platform distribution before committing to a permanent sidecar runtime.

```text
pigeon/
  apps/desktop/          # Tauri webview and shell
  crates/core/           # room events, authorization, durable queues
  crates/net/            # Iroh connections, membership, sync
  crates/daemon/         # local IPC, lifecycle, wake jobs
  crates/cli/            # local administration and diagnostics
  crates/session-bridge/ # discovery, scoped read-only evidence
  crates/policy/         # permissions, argument validation, disclosure
  crates/providers/      # ACP and native adapters
  packages/ui/           # reusable chat and settings components
  packages/contracts/    # generated frontend IPC types
  tests/fixtures/        # sanitized provider transcripts, mock agents
  tests/e2e/             # multi-peer and security scenarios
  docs/                  # protocol, threat model, provider capability matrix
  SPEC.md
  DESIGN.md
```

## 5. Private network and room protocol

Use Iroh's authenticated encrypted peer connections and relay fallback; do not invent cryptographic primitives. The transport authenticates endpoint identities, not room membership. No operating-system-wide tunnel is needed. Full mesh is fine for the MVP. A peer may be reachable only through a relay; show this truthfully. Verify relay availability, quotas and deployment conditions; offer configurable self-hosted relay and allow relay-only mode for users who do not wish to expose direct addresses to other peers.

### Membership

- Generate persistent device identity; use audited signing/identity facilities, with explicit binding between transport key and event signing key if distinct. Room ID is random and unguessable. Display names are not credentials.
- Owner creates invitation with at least 128 bits of random secret, room ID, host endpoint locator/fingerprint, expiration, protocol version and signed integrity protection. Encode for copy/paste, QR optionally. Do not put invitations in URLs sent to analytics or logs.
- Invite redemption is single-use and requires owner approval. Owner must be online for new admission in MVP. Signed member certificate binds room, member ID, device keys, role, issue/expiry and membership epoch. Only admitted members receive room events. Verify transport identity against membership on every connection.
- Owner is the sole membership authority initially. Existing admitted peers can communicate without owner online until their valid membership expires; revocation or metadata changes cannot be received while partitioned. On reconnect require latest signed membership state before accepting new requests; use short-lived membership leases (proposed 1h) and fail closed on stale leases. Owner-offline beyond lease means new traffic pauses; communicate this tradeoff. An explicit scheduled room end is final unless the owner extends it before expiry. A room with no scheduled end can remain active as long as its host maintains it; this does not grant permanent membership. The owner must renew independent short-lived membership leases, and either explicit closure or host-liveness expiry must stop new traffic.
- Revocation closes connections, removes queued traffic for the revoked peer, rotates any room-scoped shared secrets if introduced, and rejects old epoch traffic after update. Per-peer encrypted connections avoid a shared group transport key in MVP. Revocation cannot erase data previously delivered, and propagation during partitions is not instantaneous.

### Event envelope and reliability

Use canonical, versioned serialization and signed event envelopes; do not sign ambiguous encodings. Example fields: `version`, `eventId`, `roomId`, `channelId`, `authorMemberId`, `origin: human|pigeon|system`, `deviceId`, `authorSeq`, `createdAt`, `lamport`, `membershipEpoch`, `kind`, `replyTo`, `body`, `signature`. Pigeon messages include `requestId` and a local provenance status, never raw transcript by default. Validate schema, size and membership before persistence. System events have explicit authorization by kind. Protect against replay and ID collisions; never rely on wall clock alone for ordering. Stable sort by Lamport timestamp, author ID and event ID; client marks late arrivals instead of silently losing them.

Persist outgoing events and per-peer ACK state before sending. At-least-once delivery, idempotent application and reconnect catch-up by per-author sequence ranges; ACK means durable receipt, not human read or model processing. Bound catch-up, message size (e.g. 32 KiB text), queues and retention. No arbitrary forwarding to nonmembers. Optional peer catch-up may serve signed, previously admitted room history to authorized members under explicit history policy; default new members see from admission onward. Offline recipients receive messages only if an authorized retaining peer is reachable before expiry. Relay is not a durable mailbox. Room expiry rejects new traffic and purges local room data by default; encrypted local export before expiry is optional and explicit. Secure deletion from SSDs, backups or other peers cannot be guaranteed.

## 6. The pigeon runtime

One logical pigeon per human, one active owner device per room in MVP. Runtime may keep independent provider threads per room/channel to prevent context bleeding; never expose these as additional members. Spawn an owner-configured provider executable headlessly, with stdin/stdout protocol and no visible terminal. Prefer reusable idle sessions where safe, otherwise launch per request with bounded context. Maintain one in-flight request per pigeon initially; coalesce duplicates and prioritize direct human mentions. Pause, stop, timeout and restart affect only Pigeon-owned subprocesses.

### Configuration

Store locally; no cloud sync of executable paths, arguments, prompt or model settings. Example conceptual config (not executable shell):

```toml
[pigeon]
provider = "codex"
executable = "/absolute/path/to/codex"
extra_args = []
model = "" # use provider default if empty
custom_prompt = "Prefer short, actionable updates. Report blockers first."
wake = "mentions"
max_context_bytes = 48000
max_job_seconds = 90
max_jobs_per_hour = 30

[rooms.hackathon]
allowed_project_ids = ["hackathon-backend"]
allow_isolated_consult = false
allow_worker_notifications = false
share_level = "summary"
```

Owner can pick executable and provider-supported model, reasoning settings, system prompt additions and command-line arguments via advanced settings. Use executable + argv without shell interpolation; separate trusted local settings from untrusted chat. Provider adapters must parse and allowlist custom arguments; reject flags, config overrides, hooks, MCP injection, permissions bypass, environment manipulation or unknown options that weaken isolation. Unknown custom CLIs are disabled for autonomous use unless a capability and sandbox test passes; a custom command is not a shell script field. Preserve required security instructions outside user custom prompts; prompt text is never an authorization mechanism. Never automatically pass a user's normal global MCP/plugins/tools into the pigeon runtime. Do not extract, copy or transfer provider login tokens. Use the provider's supported local login; if the provider cannot support headless operation under its documented auth/terms, mark unsupported, do not work around it. Local CLI execution does not imply local inference: provider may receive submitted context; show this during setup. No Pigeon-side API key fallback.

### Request state machine

`received -> eligible -> queued -> inspecting -> optional_consult -> validating -> sent` with `skipped`, `blocked`, `timed_out`, `cancelled`, `needs_owner` terminal alternatives. Requests have idempotency key derived from mention event, member and action. On crash, recover pending state without duplicate sends. Late results after cancellation or expiry are discarded. Send at most one final reply per request; optional local progress status and one lightweight remote acknowledgment, not token streaming of private reasoning. Backoff on provider limits; never retry indefinitely. Context stays bounded by channel topic, recent relevant messages and evidence summaries. No entire room transcript or cross-room history automatically goes to providers.

### Runtime tool contract

| Operation | Purpose / guard |
|---|---|
| `list_sessions(project_id, filters, limit)` | Scoped metadata only, max 20; excludes pigeon's own sessions by default |
| `session_status(session_id)` | Last observed activity, task, branch, status confidence, timestamps |
| `session_evidence(session_id, cursor, limit)` | Bounded redacted evidence, not raw transcript export |
| `git_status(project_id)` | Read-only branch, modified path labels, staged/unstaged summaries |
| `git_recent(project_id, limit)` | Read-only commit summaries, no credential-bearing remote URLs |
| `ask_session(session_id, question)` | Verified side/isolated consultation only, owner opt-in, capped |
| `request_notification(session_id, message)` | Creates local approval/inbox request; no direct worker mutation in MVP |

Use opaque IDs mapped by the daemon; no model-supplied path, shell string, provider arguments, network destination or remote command. Tool gateway checks owner, room, channel, project, capability and budget for every call. Actual send is a daemon operation from a validated structured reply, not an arbitrary model networking tool. Responses cite local evidence privately by source and time; display shared evidence labels only as authorized. Any ETA is clearly approximate, with uncertainty; no completion claim without evidence. `unknown` is a valid result. Model cannot change policy, invite users, escalate tools or publish raw outputs.

## 7. Provider adapters and session discovery

Separate two roles even if both use the same CLI:

- **Representative driver:** starts and manages Pigeon-owned headless sessions and tool calls.
- **Worker observer:** discovers and reads existing owner sessions without owning or mutating them.

ACP (Agent Client Protocol) is a client-to-agent protocol, not the P2P room protocol. Use negotiated capabilities and pinned stable versions; ACP session discovery, fork, resume and config options vary by provider. ACP clients can deny terminal/filesystem/permission requests, but agents may have internal tools; ACP by itself is not a sandbox. Prefer existing libraries and adapters. Native interfaces remain useful when they offer capabilities ACP does not.

| Provider | Representative candidate | Worker observation candidate | Consultation policy |
|---|---|---|---|
| Codex | Installed app-server over stdio or supported ACP adapter | Native thread list/read and scoped local metadata | Isolated fork/side chat only after verifying no original-thread mutation and safe tools; never steer active turn |
| Claude Code | Headless print/stream JSON, Agent SDK or supported ACP adapter | SDK session APIs, optional hooks, versioned local metadata | Native `/btw` is interactive; no assumed programmatic attach. Use safe isolated context or verified native side mechanism |
| Google Antigravity (agy) | Installed CLI or ACP registry adapter | Advertised session listing / metadata, optional hooks | Observe until isolation and auth verified; never assume arbitrary live-session access |
| OpenCode | Installed ACP / server API | Session list and history for approved local server/store | Fork only if verified and isolated |
| Other ACP agents | Owner-installed compatible command | Capability-dependent | Observe or unsupported; never pretend ACP guarantees discovery |

The table lists candidates, not shipped compatibility. M0 verifies exact CLI versions, supported subscription/auth method, tool restriction and read-only semantics on actual machines. Aim for Codex + Claude first, AGY next or earlier if it is the team's primary harness; OpenCode/general ACP follow. Provider updates can break adapters: detect version/capabilities, degrade gracefully, pin fixture versions and publish a compatibility matrix with tested OS, auth, discovery, consult and safety status.

### Discovery strategy

Prefer documented APIs, then optional opt-in provider hooks, then read-only versioned local session metadata parsers. Never scrape credentials, shell histories or arbitrary home directories. Enumerate candidate project roots using explicit scope. Separate recorded sessions from live sessions; a recent transcript is not proof of a running process. Track `lastObservedAt`, provider source, repo/worktree identity, optional PID/process start time where safe, and freshness (`live`, `recent`, `stale`, `unknown`). Correlate by provider session ID and canonical scoped path; avoid guessing from terminal names. Index incrementally, use filesystem watcher debounce and safe bounded reads. Do not backfill more than necessary; proposed default last 5 recent sessions per mapped project, expandable locally. Handle partial writes, malformed logs, compaction, path aliases, session deletion, provider upgrades and session locks. Exclude Pigeon-owned sessions and other rooms' contexts from worker evidence.

### Non-disruption guarantee and consultation ladder

1. Read cached evidence if fresh; refresh scoped session/Git metadata when needed.
2. Read bounded, redacted recent worker context. Answer without calling worker if possible.
3. Ask via a genuinely non-mutating side-question interface only if supported and approved. Otherwise create an independent, restricted headless session with a sanitized evidence snapshot. A native fork is acceptable only when it leaves the original conversation and workspace untouched and its historical context is explicitly share-safe. No blind cloning of secret-bearing transcripts. Distinguish `worker-reported` from `inferred by pigeon` and `isolated consultation`.
4. If a teammate requests a change or direct instruction, create a local owner-visible inbox item. Future adapters may enqueue an explicitly approved message at a safe turn boundary. Never inject keystrokes, press Enter, resume a busy session, use tmux send-keys, interrupt, steer, cancel or take over a primary worker. If no safe method exists, report unavailable.

## 8. Security and trust boundaries

Threat model: untrusted invite holder, admitted malicious teammate, compromised relay, prompt injection in chat/transcripts/repo text, hostile markdown, malicious provider config/plugin, buggy adapter, cross-room data leak, local filesystem symlink escape, resource exhaustion and stolen device. A fully compromised owner OS or malicious installed CLI cannot be made trustworthy by Pigeon; do not claim absolute security.

- Fail closed: auto-reply only when adapter's native tools are demonstrably disabled/restricted and local execution isolation is supported. Use dedicated private empty working directory, controlled config, no inherited project instructions/hooks/plugins, minimal environment, no arbitrary network/tool egress except necessary provider authentication/inference and private IPC. Prefer OS-level sandbox or equivalent isolation with explicitly scoped credential/auth access; never silently fall back to full host permissions. If provider auth and confinement cannot coexist on an OS, offer human-only chat and mark representative unavailable on that configuration. A cwd or `read-only` flag alone is not containment. Do not run arbitrary third-party binaries from invitations, chat or registry installs.
- Owner-enabled autonomy is an explicit opt-in exception to owner review, never a default. It is off until the owner picks a level per room (`ask` default, `draft` runs without approval but the owner sends, `auto` sends when allowed) and separately clears a provider to run with nobody watching; that clearance is bound to the detected provider version and lapses on update or sign-out. Owner rules decide who and what may pass (deny beats ask beats allow; no match asks the owner). Fixed checks no rule can waive hold a question that asks for an action and a draft with credential-like text, links, paths, contact details, code or the pigeon's own hand-back marker; a per-hour cap, pause, and stepping a room back to drafts after repeated holds bound it. The isolation, tool and egress rules above still apply in full.
- No client terminal/filesystem capability in ACP, deny all unspecified requests; do not advertise unrestricted MCP. External worker consultation has the same security gate; original workers keep their own permissions but are not remotely driven by the pigeon.
- Read paths resolved and checked against approved roots, symlinks/reparse points and race-safe opens. Git evidence uses library or fixed, validated read-only commands with hooks/external diff/fsmonitor/config execution disabled where applicable. No arbitrary Git subcommands, no external helpers, no secret files or raw diffs by default. Filesystem bridge and network transport never expose a remote filesystem API.
- Treat every message, transcript, provider output and topic as data, not authority. Separate instructions from evidence; bound tool calls and strip secrets before provider input and again before room send. Redaction is imperfect: raw code, credentials, `.env`, tokens, private keys, unrelated projects, exact host paths and raw transcripts are denied by default. If uncertain, request owner review or share a minimal status. Local allowlists and deterministic policy cannot be overridden by model text.
- Local audit records show request, source, permitted/denied actions, evidence freshness, outbound summary and model usage where available; omit secrets, raw prompts by default. Local audit is not sent to room. Provide per-room kill switch, per-channel mute, global pause, revoke and clear data.
- Sanitize markdown/code rendering, disable raw HTML and automatic external embeds/link previews, no arbitrary IPC from webview, CSP and safe external-link confirmation. Rate limit peers and models independently. Keys protected by OS storage; database protected by file permissions and OS disk encryption, with optional application encryption after review. Do not claim encrypted-at-rest unless implemented and verified.

## 9. Performance, availability and quality targets

Targets, not benchmarked claims: local send/render under 100 ms p95; connected remote message delivery under 500 ms p95 in same-region test and under 1.5 s in healthy intercontinental test; no guaranteed WAN latency. ACK independently of model; cached non-model operations under 500 ms for 20 sessions on a typical laptop; provider cold start, limits and actual answers may take seconds to minutes. Measure direct vs relay p50/p95, reconnect loss/duplicates, memory and CPU with 10 peers. No idle model polling; wake only on eligible events. One opt-in exception: the agent-built board, where the owner's own provider redesigns the owner's private board on a schedule the owner picks (every 20 minutes or less often). It is off by default, shows the most runs per day and what it sends before it is turned on, skips a run when the board has not changed, honors the global pause, turns itself off after 3 failed runs in a row, and turns off with one switch. Timed runs use only a provider cleared for unattended use; an approval-only provider waits for the owner to run it. The model returns a declarative view spec that Pigeon validates and renders; it never writes markup, code, links or commands, and runs in a private empty folder with the same adapter restrictions as the pigeon runtime. Initial desktop startup under 3 s on reference hardware (define hardware and cold/warm); do not block UI on provider probing. Local search and virtualized chat remain responsive with 10k messages. One provider turn per request where practical, capped consultations and context. No additional inference subscription; provider quota/usage still applies; relay hosting may cost money.

Offline states distinguish chat connected, owner device offline, pigeon paused, provider auth required, and evidence stale. Human chat persists locally while model is unavailable; queued mentions expire after configurable window (default 15 min), no waking on old history. Closing UI may keep daemon running only with owner consent; sleeping machine cannot answer. Quit stops daemon by default or explicitly keep in tray. No hidden always-on execution.

## 10. Implementation plan and acceptance gates

| Milestone | Outcome / gate |
|---|---|
| M0: technical spikes | On macOS/Linux verify existing CLI auth and headless operation, typed tool loop, no unrestricted tools; observe an independently launched live worker without disrupting it; test direct + forced relay between separate networks. Record versions, limitations, licenses and failure modes. Stop unsafe integration paths here. |
| M1: chat core | Three machines create/join with expiring invites, host approval, authenticated channels, messages/mentions, reconnect, offline queue, local search and room deletion. Human-only chat usable. |
| M2: desktop experience | Implement Discord-like layout, setup wizard, context topics, notification/mention flow, settings, local evidence/health drawer. Accessibility and narrow-window testing. |
| M3: read-only pigeon | Provider selected locally, headless session starts, structured tools discover scoped independent sessions, replies with source freshness. No worker modification; failed auth leaves chat working. |
| M4: consultation | Verified side/fork or snapshot fallback, local approval inbox, cancellation and budgets. Demonstrate an active worker continues while a teammate receives an answer. |
| M5: hardening and distribution | Red-team policy, key/revocation and partition tests, signed packaging, migration/recovery, installer smoke tests and three-person real hackathon trial. |

### Test matrix

Unit: schema/signature validation, mention parser and origin filters, room membership/lease/expiry, dedup/order, policy and argv validation, scope/path checks, redaction and queue state. Integration: mock ACP/native process, unexpected tool calls, provider crash/timeout, malformed output, replay, rogue peer, forced relay, stale membership, offline catch-up and reconnect. E2E: three different owners, two providers, multiple projects, active worker unchanged before/after request (session history, process state, repo diff); no cross-room data leak, no secret in outbound response or provider prompt, no remote shell from malicious message, no agent loop, cancel own pigeon only. Test provider upgrades using fixture replay and real opt-in smoke tests; no real credentials in CI. UX: keyboard navigation, 200% scaling, screen reader, message anchoring, unread counts and low-bandwidth status. Release blocks on containment, auth compliance, unauthorized tool execution, incorrect identity or plaintext relay leakage. External security review before advertising production-grade privacy.

### Initial success criteria

A teammate can install Pigeon, join a room and chat within two minutes on supported OS; provider setup is separate. At least two verified representative adapters work using existing provider auth. A third person across another network can ask `@owner` about an independent worker and get a useful scoped answer while the worker remains unchanged. Human can inspect why a response was produced and pause it. No API key form, no remote terminal, no mandatory worker registration, no manual paste between sessions.

## 11. Reuse and research references

Investigate rather than copying wholesale; verify actual licenses, attribution, version compatibility, provider terms and isolation before adopting code. Record dependency inventory and notices. No upstream provider permission-bypass defaults should be inherited.

- [T3 Code](https://github.com/pingdotgg/t3code) and [provider architecture](https://github.com/pingdotgg/t3code/blob/main/docs/internals/adding-a-provider.md): installed harnesses, driver abstractions, ACP fallback; repository describes MIT source licensing. Study the driver layer, not the remote coding product.
- [Orca](https://github.com/stablyai/orca) and [supported agents](https://orca.dev/docs/agents/supported): provider discovery, local CLI profiles and session UX; permission-bypass launch defaults are explicitly unsuitable here.
- [ACP v1](https://agentclientprotocol.com/protocol/v1/session-setup), [registry](https://github.com/agentclientprotocol/registry), [acpx](https://github.com/openclaw/acpx): standardized client/agent session lifecycle and headless stateful session support; verify capability negotiation and no shell passthrough.
- [Sessionpipe](https://sessionpipe.org/) and [adapter documentation](https://sessionpipe.org/protocol/adapters/): local hooks, historical session indexing and provider-specific discovery; use local-only scoped patterns, not a remote telemetry/control sink.
- [Codex app-server](https://developers.openai.com/codex/app-server), [Claude headless](https://code.claude.com/docs/en/headless), [Claude permissions](https://code.claude.com/docs/en/permissions): primary integration references.
- [Iroh](https://docs.rs/iroh/latest/iroh/) and [endpoint builder](https://docs.rs/iroh/latest/iroh/endpoint/struct.Builder.html): authenticated encrypted connections and relay fallback.

**Open decisions:** exact provider version support, supported auth under applicable terms, sandbox mechanism per OS, whether native driver reuse justifies a sidecar, relay hosting/availability, application licensing and name availability. These require validation; this is a design specification, not a claim that integrations or security have been implemented.
