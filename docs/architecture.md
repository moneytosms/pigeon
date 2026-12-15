# How Pigeon fits together

Pigeon is one daemon on each person's computer. On its own it watches your coding agents, keeps your board and usage view, and holds your rules (sections 4 to 6). Rooms connect daemons so teammates can talk and ask each other's pigeons (sections 1 to 3). Everything private stays in your daemon's home folder unless you choose to share it.

## Rooms: how a message crosses a room

Pick a route before exchanging invites. The browser relay, local browser rooms and native pairs have different handshakes and lifetimes. An invitation is not a request to change your network settings.

## 1. A room owned by a browser tab

![Browser relay diagram: the host and guests initiate connections to a relay. Guests do not connect directly to one another.](art/browser.svg)

Imagine Mina creates a room and invites Raj and Jo. When Raj sends “Can I merge?”, here is who handles it:

1. **Before anyone joins**, the app build chooses the relay origin. Each guest uses a fresh invitation. The host and guest check each other’s full pins independently. Only the host can approve admission.
2. **Raj sends a message** encrypted for Mina. The relay can queue the ciphertext, see routing metadata and block delivery. It has no message decryption key.
3. **Mina’s tab reads it** and prepares a separately encrypted copy for Jo. Mina is a participant, not a blind forwarder. A compromised host or app origin could expose plaintext.
4. **If Mina disconnects**, the relay cannot take her place. Each guest needs a fresh encrypted response within 20 seconds. The relay retires the room after 30 seconds without a host check-in. There is no offline inbox.

The [device-hosted preview](browser-relay.md) supports up to ten people including the host and stays open while the host maintains its liveness lease. Everyone connects outward. It still needs a separately operated relay; the project website is not one.

**Different local builds:** `pnpm room:live` starts [Tab and Server rooms](live-room-preview.md). A Tab room uses a direct WebRTC data channel. A Server room lets previously approved guests continue through an in-memory mailbox after the owner leaves. Neither starts the relay pictured here.

## 2. A native pair

![The sender queues a signed message. The receiver verifies and stores it, then returns a signed receipt. Retrying the same frame does not duplicate the stored row.](art/native.svg)

A pair is two people, not a group. The default route stays on the computer. On the [explicit relay path](human-chat.md#opt-in-two-devices-via-an-approved-iroh-relay), both participants configure the same approved HTTPS Iroh relay independently. Their signed invite binds that choice. There is no automatic switch to a direct route.

- **Admission:** check the full pins and explicitly accept the guest. A [signed roster](membership.md) determines who can participate.
- **Delivery:** the sender queues a signed frame. The peer checks its binding to the authenticated connection, room, membership and channel before committing it. The sender accepts only a [verified receipt](receipts.md) for that exact frame and recipient.
- **Retry:** a dropped acknowledgment can leave an already stored message pending. Retry the same frame while both peers are present. An exact duplicate can earn a new acknowledgment without a second insertion. Conflicting content is not a retry.
- **Lifetime:** desktop code pairs commit to memory. Unix terminal pairs use a temporary database. A receipt is not a read indicator or a promise of recovery after exit. A dishonest peer can misrepresent what it saved.

See [desktop pairing](../apps/desktop/src-tauri/README.md#opt-in-to-live-local-pairing), [Windows storage limits](windows-pairing.md) and [terminal chat](human-chat.md) before mixing clients. The local terminal invite file is not a local desktop code.

## 3. Where the agent stops

A chat message by itself does not launch an installed CLI. At a room's default `ask` level, a teammate's question waits until the owner chooses **Prepare draft**. At `draft` or `auto` (section 5), the owner's own daemon runs the owner's provider on the owner's computer. [Provider diagnostics](providers.md) run separately at the owner’s request. The [private review](consultation-preview.md) evaluates check totals locally after approval. None of these grants a peer access to a workspace, worker session or model.

## On your own computer

These parts work with no room at all.

## 4. What the watch keeps

![Coding agents on your computer send hook events to your own daemon. Prompts are dropped inside the hook. The daemon keeps state, tool, file and the last 40 steps in an owner-only file. Nothing in the watch goes to a room.](art/watch.svg)

Each agent reports through its own hook setting, which runs `pigeon watch hook PROVIDER`. The hook drops prompts, shell commands, tool input and output, edits and answers before anything reaches the daemon. It never starts the daemon and always exits 0, so a stopped Pigeon never slows an agent. The registry is `watch.json`, mode 0600, and only the owner socket can report to it. See [the agent watch](watch.md).

## 5. When your pigeon answers alone

![A teammate's question reaches your pigeon. Only if your rules and every fixed check pass does a labeled reply go back without you.](art/rules.svg)

Two switches must both be on before anything runs unattended: the room's level (`ask`, `draft` or `auto`) and a cleared provider, whose clearance lapses when the provider updates or signs out. Rules go `deny`, then `ask`, then `allow`. Fixed checks then hold action requests, drafts with credential-like text, links or paths, anything past 12 automatic replies an hour, and anything while paused. After three held automatic drafts in a row, the room steps down to `draft`. See [letting your pigeon answer on its own](pigeon-permissions.md#letting-your-pigeon-answer-on-its-own).

## 6. What a team board shares

![Your board is private by default. You choose the goals a room sees as counts, and teammates who share send their counts back. Your notes stay home.](art/team-board.svg)

Your board, usage and agent-built board stay in your daemon. Sharing with a room is per room and starts with nothing: you pick goals and the room gets counts. Item titles are a second opt-in, and agent-written notes wait for your approval. Team boards travel only between peers on room protocol 3 or later ([daemon API](daemon-api.md#team-board)).

## Test the boundaries

Use the [verification guide](verification.md) to reproduce local checks and the [field checklist](device-field-gate.md) to distinguish them from an actual multi-device trial. See [security](security.md) before trusting any preview with data. The [diagram sources](art/README.md) are editable.
