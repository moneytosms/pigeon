# Pigeon permissions and room replies

A Pigeon uses a small typed tool boundary, not terminal access. A room mention
is an untrusted question from an admitted participant. It does not confer
access to the owner's computer or authorize an existing worker session to run
anything. No provider gets filesystem, process, network, shell, or generic
send tools through this interface.

## Where a pigeon reads

In a room, a teammate's question reaches your Pigeon only for the provider
and projects you chose for that room (**Your pigeon** in the app, or
`pigeon bind --room ROOM --provider ID --projects NAMES`). The provider runs
in a fresh, restricted session with read-only Git evidence from those
folders. It never attaches to, resumes or writes to a coding session you
have open. Private questions about your own sessions go through **Agents >
Ask** and stay on your computer.

## The pigeon's standing rules

Every provider turn starts with the same rules, kept in
[`pigeon-rules.txt`](../crates/daemon/src/provider/pigeon-rules.txt). Codex
also receives them as base instructions. After the rules comes one line of context that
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
