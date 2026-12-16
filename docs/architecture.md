# How Pigeon fits together

Pigeon is one daemon on each person's computer. On its own it watches your coding agents, keeps your board and usage view, and holds your rules (sections 4 to 6). Rooms connect daemons so teammates can talk and ask each other's pigeons (sections 1 to 3). Everything private stays in your daemon's home folder unless you choose to share it.

## Rooms: how a message crosses a room

Each person runs a daemon. It owns room state, admits members and routes messages while it is online. A room holds up to ten people including its host. Room state lives in the Pigeon home (`~/.pigeon` by default); see the [daemon API](daemon-api.md).

## 1. Host-delivered rooms

The host delivers messages and syncs them to room members. Devices connect over Iroh, which uses built-in relays when needed; room traffic is encrypted and membership is checked by the daemons. Rooms deliver while the host daemon runs. The host can approve or remove members and issue one-use invites.

## 2. Browser guests

The browser guest page can join a room by invite. It connects to the host and does not run agents or keep an offline inbox. The native daemon continues to own room state and delivery.

## 3. Where the agent stops

A chat message by itself does not launch an installed CLI. At a room's default `ask` level, a teammate's question waits until the owner chooses **Prepare draft**. At `draft` or `auto` (section 5), the owner's own daemon runs the owner's provider on the owner's computer. [Provider diagnostics](providers.md) run separately at the owner’s request. None of these grants a peer access to a workspace, worker session or model.

## On your own computer

The watch is local; autonomy and team board sharing use rooms.

## 4. What the watch keeps

![Coding agents on your computer send hook events to your own daemon. Prompts are dropped inside the hook. The daemon keeps state, tool, file and the last 40 steps in an owner-only file. Nothing in the watch goes to a room.](art/watch.svg)

Each agent reports through its own hook setting, which runs `pigeon watch hook PROVIDER`. The hook drops prompts, shell commands, tool input and output, edits and answers before anything reaches the daemon. It never starts the daemon and always exits 0, so a stopped Pigeon never slows an agent. The registry is `watch.json`, mode 0600, and only the owner socket can report to it. See [the agent watch](watch.md).

## 5. When your pigeon answers alone

![A teammate's question reaches your pigeon. Only if your rules and every fixed check pass does a labeled reply go back without you.](art/rules.svg)

Two switches must both be on before anything runs unattended: the room's level (`ask`, `draft` or `auto`) and a cleared provider, whose clearance lapses when the provider updates or signs out. Rules go `deny`, then `ask`, then `allow`. Fixed checks then hold action requests, drafts with credential-like text, links or paths, anything past 12 automatic replies an hour, and anything while paused. After three held automatic drafts in a row, the room steps down to `draft`. See [letting your pigeon answer on its own](pigeon-permissions.md#letting-your-pigeon-answer-on-its-own).

## 6. What a team board shares

![Your board is private by default. You choose the goals a room sees as counts, and teammates who share send their counts back. Your notes stay home.](art/team-board.svg)

Your board, usage and agent-built board stay in your daemon. Sharing with a room is per room and starts with nothing: you pick goals and the room gets counts. Item titles are a second opt-in, and agent-written notes wait for your approval. Team boards travel only between peers on room protocol 3 or later ([daemon API](daemon-api.md#team-board)).

## Room context

The owner’s daemon maps each room to named projects in a local library. A project can group several folders. The daemon checks folder identities and ranks excerpts separately in each assigned folder before passing labeled evidence to the provider. Other rooms do not inherit access. Changing access cancels pending drafts, clears room memory and resets automatic replies to Ask.

Recent direct mentions and approved replies supply context only within the same room and channel. Older exchanges are compacted locally. Peer presence carries status and working state. Project paths, room prompts and memory stay out of presence messages.

## Test the boundaries

Use the [verification guide](verification.md) to reproduce local checks and the [field checklist](device-field-gate.md) to distinguish them from an actual multi-device trial. See [security](security.md) before trusting any preview with data. The [diagram sources](art/README.md) are editable.
