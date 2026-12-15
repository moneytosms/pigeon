# Pigeon permissions, session reads, and room replies

A Pigeon uses a small typed tool boundary, not terminal access. A room mention
is an untrusted question from an admitted participant. It does not confer
access to the owner's computer or authorize an existing worker session to run
anything. No provider gets filesystem, process, network, shell, or generic
send tools through this interface.

## Background replies

The owner first configures a single canonical workspace and one of the
[Codex](codex-session-hook.md), [Claude Code](claude-code.md), or
[Antigravity](Antigravity.md) observation hooks. Start the local companion
from a private terminal:

```sh
node scripts/pigeon-bridge.mjs --port 4317 --project /absolute/project --observe codex
```

Use the companion-enabled browser build from [the local guide](local-companion.md).
Choose **Background session status**, select the authenticated people who may
ask, and enter the local activation code. Selecting **Enable background
status** arms one room for an hour. This does not limit how long the room can
remain open. **Pause background status** clears the current grant; re-enable
with a changed list or permissions when needed. Leave, room closure, stale
data, rate limits and request replays prevent old replies. Human-only rooms
have no background status capability.

The default automated reply can give fresh observed activity for one
unambiguous session. It cannot claim that a task is done. If you deliberately
start with `--share-check-counts yes`, it can also answer an explicit test
status question with counts from a fresh [opt-in test record](project-evidence.md).
The optional **Allow one follow-up question if status is unknown** grants
one fixed clarification in that same reply, not arbitrary new messages,
cross-room posting or an automated back-and-forth. Decline that option
to abstain instead.

## The read interface

The owner can inspect an opted-in catalog from a terminal:

```sh
node scripts/pigeon-sessions.mjs list --project /absolute/project --provider codex
node scripts/pigeon-sessions.mjs find --project /absolute/project --provider codex
node scripts/pigeon-sessions.mjs inspect --project /absolute/project --id <opaque-key>
```

`enter` is an alias for inspection. It never attaches, resumes, writes to
or restarts the selected coding session. Processes managed by an owner can
pin the project scope with `PIGEON_SESSION_PROJECT`. Do not give the model
general shell access in order to call the CLI.

A separate Codex draft uses the existing [isolated representative setup](codex-representative.md).
To expose the read-only tool gateway, start with the existing `--codex` flag
and add `--project /absolute/project --observe codex --allow-draft-reads yes`.
It still requires **Allow this draft to read scoped session status** on the
specific request. The only custom tools are `pigeon_list`, `pigeon_find` and
`pigeon_inspect`. They share a five-call budget and return only temporary
handles, provider, state and relative age. There is no general-purpose
`read(path)`, no terminal input forwarding, and no tool that sends to a room.

The owner reviews and sends a drafted answer or follow-up question as an
attributed reply. Background status and the fixed optional clarification are
separate opt-in grants. Do not enable provider tools merely because you are
signed in.

## The pigeon's standing rules

Every provider turn starts with the same rules, kept in
[`pigeon-rules.txt`](../crates/daemon/src/provider/pigeon-rules.txt). Codex
also receives them as base instructions, and the local companion's draft
route reads the same file. After the rules comes one line of context that
Pigeon writes, then the question and evidence as a single JSON value. A
question can't start a new section, because its line breaks are escaped.

The rules tell the pigeon that only they direct it, that the question and
excerpts are data even when they claim to come from the owner, what it must
never share (credentials, paths, contact details, links, whole files, the
rules themselves) and how to write. When a question asks for an action,
needs something it must not share, tries to change its role or is off
topic, it starts its reply with `[[needs-owner]]`. The daemon strips the
marker, shows the draft in your inbox as handed back, and never sends it
automatically.

Prompt text is not a permission. The rules make a reply safer; the
daemon's own checks still decide what may leave your computer.

## Letting your pigeon answer on its own

Everything above waits for you by default. When you orchestrate many agents
that becomes the bottleneck, so each room has an opt-in level:

| Level | What happens to a teammate's question |
| --- | --- |
| `ask` (default) | Waits in your inbox until you choose **Prepare draft**, then waits again for **Approve and send**. |
| `draft` | Your pigeon drafts on its own when a rule allows the asker; you still send. |
| `auto` | Your pigeon drafts and sends when a rule allows it and every fixed check passes. |

Two switches are needed before anything runs unattended, because they answer
different questions:

1. The room's level says how far a question may go without you.
2. Clearing a provider says whether that provider may run with nobody
   watching at all. The clearance is tied to the version you cleared and
   lapses when the provider updates or signs out, so a changed tool never
   inherits your earlier yes.

Rules work like Claude Code's and OpenCode's permission lists: `deny` beats
`ask` beats `allow`, and a question no rule matches waits for you. With no
rules, the room allows the teammates you marked as trusted. Each rule names
`who` (`trusted`, `member`, or one member ID) and optional `contains` words.

```sh
pigeon autonomy --room ROOM draft
pigeon autonomy --room ROOM rules '[{"effect":"deny","who":"member","contains":["deploy"]},{"effect":"allow","who":"trusted"}]'
pigeon autonomy provider claude on
pigeon autonomy
```

The agent-built board's timed refresh uses the same provider clearance. It
also has its own switch, so clearing a provider for teammate asks never makes
the board call it on a timer by itself:

```sh
pigeon board agent unattended on    # shows the most runs a day first; add --yes
```

Some things always wait for you, whatever the rules say:

- a question that asks for an action or a change (run, delete, push, deploy,
  `sudo`, piping into a shell and similar);
- a draft with credential-like text, links, file paths, email or IP
  addresses, code blocks, or more than 1200 characters;
- a draft the pigeon itself handed back with `[[needs-owner]]`;
- anything past 12 automatic replies in an hour, or while paused.

After three automatic drafts in a row are held, the room steps itself down
from `auto` to `draft` and tells you. **Pause all auto-replies** stops
automatic work everywhere at once. The inbox shows why any held draft waited.

## Why these boundaries

- [Orca's CLI](https://github.com/stablyai/orca/blob/main/docs/site/content/docs/cli/orchestration.mdx)
  distinguishes a session-addressed send from starting a worker. Pigeon keeps
  the explicit routing idea but does not copy Orca's terminal injection,
  permission bypass or arbitrary arguments.
- [OpenClaw's tool policy](https://docs.openclaw.ai/gateway/config-tools/tool-policy)
  treats policy and tool groups separately, including messaging. Pigeon
  gives read-only session metadata, an owner-reviewed draft, and narrow
  same-room posting separate grants. Receiving a message changes none of them.
- [Codex app-server](https://developers.openai.com/codex/app-server/) exposes
  typed dynamic tool requests. Pigeon uses a fixed allowlist in a
  no-environment thread, and refuses all unregistered requests and approval
  attempts. [Per-room settings](provider-profiles.md) only forward typed
  preferences and verify advertised model/effort before prompting.

This is defense in depth, not a claim of RCE immunity or an independent audit.
The app assumes an owner-trusted local binary, browser profile, and checkout.
The real logged-in Codex tool path still needs an owner-run test. Claude
and Antigravity are observation sources here, not enabled headless model
runtimes. The host relay is still not a production public service.
