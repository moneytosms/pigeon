# Pigeon owner API

The CLI, terminal, desktop and local web clients talk to one daemon. Only the daemon owns the database, keys, permissions and provider processes. A remote room peer is **not** a client of this API.

## Build and try it

On Linux or macOS with rustup, a C toolchain and the usual platform development tools, build the Rust workspace (including the lean CLI, TUI and daemon) from the repository root:

```sh
cargo build --locked --workspace
```

The repository pins Rust in `rust-toolchain.toml`. No GUI toolkit, Node or agent account is needed for this smoke test. The desktop shell has a separate frontend build.

```sh
(
  export PIGEON_HOME="$(mktemp -d /tmp/pigeon.XXXXXXXX)/state"
  export PIGEON_TEST_PROVIDER=1
  p=./target/debug/pigeon
  "$p" daemon start
  "$p" name Mina
  "$p" send 'First note'
  "$p" daemon stop
  "$p" tail                      # autostart; First note is still here
  "$p" --json providers
  "$p" ask --provider fake 'hello'
  "$p" sessions --provider fake
  "$p" query --provider fake --session-id fixture 'hello'
  "$p" daemon stop
)
```

Use the same executable for `daemon start`, `daemon status`, `daemon stop` or the foreground `daemon run`. Starting twice reuses the daemon. A normal command starts it on demand. The fake adapter is enabled only when **the daemon starts** with `PIGEON_TEST_PROVIDER=1`. It echoes a question, never inspects a project and cannot prove real provider behavior.

### Start at login (opt-in)

Rooms only deliver while your daemon runs. `pigeon daemon autostart on` writes one per-user login entry that runs this executable with `daemon run`, carrying `PIGEON_HOME` if it is set:

- Linux: a systemd user unit at `$XDG_CONFIG_HOME/systemd/user/pigeon.service` (default `~/.config`), linked into `default.target.wants`.
- macOS: a LaunchAgent at `~/Library/LaunchAgents/dev.moneytosms.pigeon.daemon.plist` with `RunAtLoad`.

Pigeon never calls `systemctl` or `launchctl`, so the change takes effect at your next login; run `pigeon daemon start` to start now. The daemon restarts only after a crash, never after `pigeon daemon stop`. `pigeon daemon autostart status` says whether the entry exists and whether it still points at this executable and home (run `on` again after moving the binary). `off` removes only files that carry Pigeon's marker line and a wants link that points at them. Paths that need quoting (`"`, `\`, `%`, `$`, backticks or control characters) are refused. With `--json` each form returns `{enabled,current,platform,file}`.

## Connect

Default directory: `$HOME/.pigeon`. To isolate a profile, set `PIGEON_HOME` to a short absolute path beneath a trusted parent. Use the same value in each client. The directory is private (0700); the Unix stream socket `daemon.sock` and singleton lock `daemon.lock` are private (0600). Linux also checks the connecting UID. Directory and socket must belong to the effective user; unsafe paths are rejected, not silently repaired. Any process running as this user is inside the trust boundary. Do not expose the socket through a network proxy or forward arbitrary JSON from a renderer or peer.

Open **one connection per request**. Send a UTF-8 JSON object and one LF byte. Read one LF-terminated reply, or keep reading for `subscribe`. Maximum frame sizes, including LF: request 256 KiB, response 8 MiB. Clients should bound reads and retry only safe operations. A disconnected sender may already have committed its message.

```json
{"op":"send","room":"local","text":"Can we ship?"}
{"ok":true,"data":{"room":"local","id":"1","author":"local","name":"Mina","at":1800000000,"mine":true,"kind":"human","text":"Can we ship?","delivered":true}}
```

An unsuccessful reply has no data: `{"ok":false,"error":"invalid"}`. Error codes include `invalid_frame`, `invalid_json`, `unsupported`, `invalid`, `too_large`, `busy`, `cancelled`, `not_found`, `name_required`, `room_unavailable`, `invalid_invite`, `invite_needs_update`, `invite_expired`, `invalid_expiry`, `invalid_relay`, `device_key_unavailable` (the room key is in the OS secret store but cannot be read; see [identity.md](identity.md)) and `provider_unavailable`. Treat unknown codes as failures. The Rust helpers in `crates/daemon/src/ipc/client.rs` unwrap the envelope. Pass an absolute path to the trusted CLI binary to `ensure`.

## Messages and rooms

Every request includes `op`. A question mark after a field below marks it optional, not part of its name.

| Operation | Fields | Reply data |
|---|---|---|
| `status` | none | `{pid,name,app,protocol,network,update?,release?}`. Empty name means setup is needed for shared rooms. `network` is the `relays` reply once room storage is open, otherwise null. `update` is a teammate's newer build, see [Versions and updates](#versions-and-updates). `release: {current,latest}` appears only when a release install knows of a newer published tag. |
| `profile` | `name?` | Read or set the display name; returns status. |
| `notify_settings` | `enabled?,preview?,room?,muted?` | `{enabled,preview,muted}`. Alerts are on and previews off by default. `room` and `muted` go together to mute or unmute one room. The desktop app reads this to decide when to alert; the daemon itself never shows notifications. |
| `stop` | none | `{stopping:true}`. The Rust client waits for socket retirement. |
| `send` | `room?,text,target?,reply_to?,channel?` | Stored message. Only shared rooms allow a target member ID, a `reply_to` message ID or a channel. A reply stays in its parent's channel. |
| `tail` | `room?,limit?,channel?` | Messages oldest first, default last 50. Use 1 to 100. With `channel`, only that channel. |
| `search` | `query,room?,limit?` | Messages whose text or author name contains every word of `query`, newest first, each with `room_name`. Covers the local room and every shared room unless `room` narrows it. Up to 8 words and 200 characters; limit 1 to 50, default 20. Matching ignores case and treats `%` and `_` as plain text. Search runs on this device only. |
| `subscribe` | `room?` | Continuous events, described below. |
| `rooms` | none | Shared room summaries. |
| `members` | `room` | One summary: `{id,name,state,owner,ends,mine,members,pending,unread,mentions,first_unread,compat?,relay,path}`; mine is the local device ID. |
| `read` | `room,through?` | `{room,unread,mentions,first_unread}` after moving this device's read cursor to `through` (a message ID) or the latest message. |
| `invite` | `room?,name?,expires?,ends?` | `{room,link,expires_at}`. Omit room to create a room. `expires` is the link's lifetime in seconds, 300 (5 minutes) to 604800 (7 days); default 86400 (24 hours). `expires_at` is the Unix-seconds deadline, also stated in the link. `ends` is the room's lifetime: `24h`, `48h`, `7d` or `none` (default), only accepted when creating. Each unused link stays valid until it is used or expires; a room keeps its newest 32. Treat the link as private. |
| `join` | `link` | `{room,state}`; pending until the host approves. `invite_needs_update` means the link came from a newer Pigeon. Fails with `invite_expired` when the link's stated deadline passed more than 5 minutes ago. The link may be pasted with surrounding text or as the code alone. Joining a room you already asked to join answers with its current state; a fresh link lets a declined or removed device ask again. |
| `approve`, `decline`, `remove` | `room,member` | Host action: `{room,member,state}`. Use the member ID, not the display name. |
| `room_rename` | `room,name` | Host action: rename for every member. Returns the summary. |
| `room_extend` | `room,ends` | Host action, before the end passes: move a scheduled end later by `24h`, `48h` or `7d` (a room with no end gets one counted from now), or remove it with `none`. Returns the summary. |
| `room_end` | `room` | Host action: end the room now. Final. Returns the summary with state `ended`. |
| `room_leave` | `room` | Member action: delete this device's copy and tell the host. Returns the summary with state `leaving`, then `left`. |
| `channels` | `room` | `{room,owner,version,channels}` in display order, described below. |
| `channel_mute`, `channel_unmute` | `room,channel` | Your pigeon only, local: `{room,channel,name,muted}`. Any member, described below. |
| `channel_create` | `room,name,category?` | Host action: the new channel. |
| `channel_rename` | `room,channel,name` | Host action: the channel, same ID. |
| `channel_archive` | `room,channel,archived?` | Host action. `archived` defaults to true; false reopens it. |
| `channel_move` | `room,channel,position?,category?` | Host action. Position 1 is the top. An empty category clears it. |
| `channel_topic` | `room,channel?,topic?,purpose?,repository?,workstream?,conventions?,owners?` | Host action: the channel. Absent fields stay; an empty string clears one. |
| `pin`, `unpin` | `room,channel?,message` | Host action: the channel with its `pins`. Repeating either is harmless. |
| `pins` | `room,channel?` | `{room,channel,pins:[{id,message}]}`, oldest pin first. |
| `relays` | none | `{relays,custom,active,relay_only,endpoint}`, described below. Works before a name is set. |
| `relays_set` | exactly one of `add`, `remove`, `relays`, `relay_only` | Same as `relays`. `add`/`remove` take one URL, `relays` replaces the list (empty means built-ins), `relay_only` is a boolean. Errors with `invalid_relay`. |

`relays` is the owner's own relay list (empty for the built-ins) and `active` the list the endpoint uses. Each URL is `https://` with a DNS name, an optional port and nothing else, at most 64 characters, four at most; input is lowercased and given a trailing slash. `relay_only` is the setting, on by default. `endpoint` is what is running now: `{running,relay_only,home_relay,direct_addresses}`; `direct_addresses` counts the addresses this device would offer peers and stays 0 in relay-only mode. In a room summary, `relay` is the relay in use (your home relay for rooms you host, the relay dialled for rooms you joined) or null, and `path` is `relay`, `direct` or `unknown`. Invites made with custom relays carry them; see [your own relay](self-hosted-relay.md).

Unread state is a private cursor on this device. It is never sent to peers and other members can't see what you've read. `unread` counts messages from others after the cursor, `mentions` the subset that target you, and `first_unread` is the oldest of them or null. Your own messages and request receipts never count. The cursor never moves backwards; a message from another room, or another member's private receipt, is refused. The local notebook always reports zero.

An invite is single use, and a room has at most one live invite: creating another replaces the previous one. The host stores each invite's deadline and declines a redemption after it exactly as it declines a wrong secret, so the joiner cannot tell the two apart. The deadline in the link only lets a joiner refuse a clearly stale link early; the host's stored deadline decides. Links made before invites expired carry no deadline and still parse; the host gave their stored invites 24 hours from the upgrade.

Omitting the room for a message selects `local`, a private notebook outside all peer outboxes. Notes persist in SQLite, with a 32 KiB body limit. Shared room messages have a 4096-byte limit and fewer than 16 newlines. IDs and authors are opaque strings; times are Unix seconds. Never supply `kind`, `author`, `local_name`, `mine` or `delivered`. A shared message can carry `target` or `reply_to`; absent values may be null. A pigeon answer references the question ID via `reply_to`.

To reply as a person, send `reply_to` with the 32-character ID of an earlier message in the same shared room. The daemon always sends a reply as `kind:"human"`; a client can never choose `pigeon` or `ask_status`. The parent must be a person's message or a pigeon answer that you have received; the host refuses a missing parent, a parent from another room, a private `ask_status` receipt or history from before you joined. Any number of people may reply to the same message, and a reply may also carry `target` to mention someone. The local notebook does not accept `reply_to`. Delivery means local persistence in the notebook or host acceptance in a shared room, **not** that someone read the message.

### Room lifetime

A room lasts until its host ends it unless the host chose `ends` when creating it. `ends` in a summary is a Unix time, or null for no scheduled end; members learn it, renames and the end from the host on their next sync. The host enforces the end by its own clock: once it passes, or after `room_end`, the host answers every request for the room with a final `ended` status and accepts no posts, invites or extensions. A member refuses new sends once its own clock passes the end, and deletes its copy five minutes later (or as soon as the host says `ended`), so that an extension made just before the end can still arrive.

Ending, expiring and leaving delete the room's messages, private receipts, roster and invites from this device. The room stays listed as a tombstone with its ID, name, host and state (`ended` or `left`, briefly `leaving` while the member tries to reach the host for up to a minute). A member that left is marked removed at the host and cannot rejoin with a new link. Deletion cannot reach other devices that are offline, backups, or messages already copied elsewhere.

Summary states: `open`, `pending`, `offline` (member view, no recent host contact), `declined`, `removed`, `leaving`, `left` and `ended`.

### Versions and updates

Shared rooms speak a numbered room protocol (currently 3, QUIC ALPN `pigeon/team/2`). Protocol 3 adds shared team boards; they travel only between peers that both announce 3 or later, so a host still serves protocol 2 members as before and the ALPN is unchanged. Every handshake carries the sender's protocol and Pigeon release, and new invite links carry the protocol too. When two builds can't talk, both sides say so instead of the room going quiet:

- **Room summary (joiner):** `compat` is `"host_outdated"` when the host was confirmed to speak only the first protocol (`pigeon/team/1`), or `"update_required"` when the host answered that this build is too old. It is absent otherwise, including when the host is simply offline. `state` keeps its usual value, and the mark clears after the next successful sync.
- **Room summary (host):** a member or pending row has `outdated:true` when that device last connected with a protocol this host no longer serves. The old device receives no roster or messages, only a connection close with a short reason. The mark clears when it reconnects on a current build. It is never sent to other members.
- **`join`:** an invite from a newer Pigeon fails with `invite_needs_update` rather than `invalid_invite`.

`status` is the input for an "update available" hint:

```json
{"pid":4271,"name":"Mina","app":"0.9.0","protocol":3,"update":{"app":"0.10.0","protocol":3,"seen":1800000000}}
```

`app` and `protocol` describe this build. `update` appears only when an authenticated room peer (a pinned host, or an approved or pending member of a room this device hosts) announced a newer release, compared by semver, or the same release with a newer protocol. `seen` is when it was recorded, in Unix seconds. Malformed or older strings are ignored. The value is persisted, so it survives a restart, and it disappears once this build catches up. It is a hint from peers, not a verified release: fetch and check the actual release before installing anything. The daemon makes no network call for it.

### Channels

Every shared room starts with `#general`, whose ID equals the room ID. A channel row is `{id,name,category,archived,general,position,topic,context,pins,muted}`; `muted` is this device's local setting, described under requests below. Wherever a request takes `channel`, pass the stable ID or the current name, with or without `#`, ignoring case; prefer IDs, because names can change. Without `channel`, `send` posts to `#general`, and messages from older peers that carry no channel belong to `#general`. Every message reply includes its resolved `channel` ID. A pigeon reply or request receipt always stays in its question's channel.

Only the room host changes channels. Names are 1 to 32 visible characters without spaces or a leading `#`, unique in the room ignoring case, archived channels included. A category is an optional label of up to 40 characters. A room holds at most 32 channels. `#general` can be renamed but not archived. An archived channel stays readable; the host refuses new posts to it, including posts queued before a member learned of the archive (they appear with `failed:true`).

Each change produces a new version of the room's channel list, signed by the host. Members receive the whole list during their normal sync whenever their version is older, and verify it against the host key in their invite. A member admitted later therefore sees every channel, even though it receives no messages from before its admission. Until a member's first sync, it sees `#general` only. All channels have the same membership; a channel is not private.

A channel can carry a short `topic` and structured `context`: `purpose`, `repository` (a label such as `web-app`, never a local path), `workstream`, `conventions` and `owners`. Each is one line of plain visible text, at most 200 bytes, without leading or trailing spaces. Members display them as text. They are not instructions: no pigeon passes them to a provider, and they never change a binding, trust or any permission. The host can pin up to 50 messages per channel; a pin must name a message the host accepted into that channel, and a private request receipt cannot be pinned. Topics, context and pins travel inside the signed channel list, so a member admitted later receives them. Pins are IDs only: `pins` returns `message:null` for a message this device does not hold, such as one posted before the member was admitted. An archived channel also refuses topic and pin changes.

Channel errors use these codes: `not_owner`, `unknown_channel`, `channel_exists`, `channel_limit`, `channel_archived`, `general_channel`, `invalid_name`, `invalid_category`, `invalid_position`, `invalid_channel`, `invalid_topic`, `invalid_context`, `unknown_message`, `pin_limit` and `too_many_muted_channels`. The `local` notebook has no channels; passing `channel` there is `invalid`.

### Live events

1. Send `{"op":"subscribe","room":"local"}`. Wait for the first status frame to establish the subscription.
2. Request a tail snapshot on a separate connection, then merge events by room and message ID. A message may appear in both.
3. Each event arrives in the normal success envelope. Example data:

```json
{"event":"status","state":"running","name":"Mina","pid":4271}
{"event":"message","message":{"id":"2","room":"local","text":"Next","at":1800000001,"mine":true,"delivered":true,"kind":"human","author":"local","name":"Mina"}}
```

A shared-room status contains `room,state,members,pending`; a `delivery` event updates an existing message by ID. The stream carries every channel of the room; filter message events by `message.channel`. Status repeats roughly every ten seconds. A final `stopping` status, EOF or an error ends the subscription. On reconnect, repeat the snapshot procedure. If a burst outruns the shared stream's 200-row comparison window, `resync_required` signals lost overlap; this stream is not an archive.

## Providers and sessions

| Operation | Fields | Reply data |
|---|---|---|
| `providers` | none | Array of `{id,installed,version,signed_in,sign_in,approval_only}`. Version and signed-in state may be null. |
| `sessions` | `provider,project` | Array of `{id,project,state,at}`. The ID is adapter-scoped; the timestamp is in seconds. |
| `ask` | `provider,project,question,request_id?` | `{answer}` from a new project-only question, not session history. The provider receives up to five source excerpts and a read-only Git summary of that project (see the [provider README](../crates/daemon/src/provider/README.md)). |
| `query` | Same as ask plus `session_id` | `{answer}` from an existing session snapshot, without writing a turn into that session. |
| `cancel` | `request_id` | `{cancelled:true}` acknowledges a cancellation request, not completion. |

Use `claude`, `codex`, `opencode` or `agy`. Installation is not proof of authentication. Display sign-in guidance as text, never execute it. A missing capability is an error, not permission to choose a less restricted mode. Only the test adapter allows omitting the project. Pass the absolute path of an existing project directory, not the filesystem root. Questions must contain 1 to 8192 bytes of nonblank text. The daemon admits up to eight concurrent asks/queries and rejects duplicate in-flight IDs. For cancellation, choose a unique 1 to 128 character ID using letters, digits, dot, hyphen or underscore, and keep the original request open. On a **second** connection send `{"op":"cancel","request_id":"example-1"}`. Cancellation applies to Pigeon work, never the user's existing interactive session.

The [agent watch](watch.md) adds `watch`, `watch_label`, `watch_forget` and the socket-only `watch_event`.

## Teammate requests

A client resolves an explicit mention to a roster member and sends a human message with `room`, `target` (member ID) and `text` (question). Do not treat arbitrary occurrences of @ in prose or code as intent. The following operations run on the **recipient's private socket**. Neither a local project path nor a draft belongs in public room traffic.

- `project_save`: `name,folders` (include `previous` when editing and `confirm_rooms` with the affected room count when in use) manages the owner-local project library. Use an absolute directory path or a path starting with `~/`. Each folder must exist and resolve without symlinks. A project may include multiple folders. `project_remove` takes `name` and refuses a project assigned to a room. `ask_settings` returns this private `library` and the bound room's selected `projects`.
- `ask_binding`: `room,provider,projects` selects named projects from the library. The legacy `project` absolute-path field still binds a single folder. An empty `projects` array clears the binding. A binding can use up to eight folders total; rebinding clears trusted members and resets autonomy to Ask. `ask_settings` with `room` reads the private binding, selected projects, profile, trusted IDs, `paused` (global) and `room_paused`.
- `ask_profile_set`: `room` and provider-specific `model`, `effort`, `summary`, `verbosity`, and `prompt` fields set the owner's room profile. Omitted fields clear that override. Invalid or unsupported fields fail validation. The profile is local and applies to later prepared drafts.
- `ask_inbox`: optional `room`. Use the returned `request_id` in `ask_review` with `decision:"prepare"` to permit drafting, `"decline"` to decline or `"approve"` to publish a reviewed draft. Only approve accepts an optional replacement `text`. Preparing does not approve publication.
- `ask_trust`: `room,member,enabled` (boolean). Trusted members are who the default autonomy rule allows; trust alone never makes a pigeon run on its own. `ask_pause`: `paused` (boolean) controls automatic replies in every room. `ask_log` with optional `room` lists sent automatic replies.
- `ask_pause` with `room,paused` is that room's kill switch. A paused room never drafts or publishes, not even an owner-prepared or approved reply (approve fails with `room_paused`); running work for it is cancelled and declined. Other rooms keep working, and queued requests stay until they expire, so they can still run if you resume within the review window. Global pause still wins: resuming a room does not lift it. Room pause survives rebinding and clearing. Returns `{room,paused}`.
- `ask_clear`: `room`. Removes that room's binding, trusted IDs, queued requests and sent log, and cancels its running provider work. Requests sent before the clear never re-enter the queue, even after rebinding. Returns `{cleared:true,removed}` (entries removed). It is local only: nothing is sent to the room, and already delivered replies stay with their recipients.
- `presence`: optional `mode` (`available`, `dnd` or `auto`) and `status` (at most 160 UTF-8 bytes). The mode and status are local presence shared with room members. DND holds queued automatic work and cancels in-flight work that the owner has not prepared; held questions can resume when DND ends. Owner-prepared drafts remain under the existing review rules. Returns the current `status`, `mode`, whether work is `working`, and any cancelled request IDs.
- `channel_mute` / `channel_unmute`: `room,channel` (ID or name, as for other channel requests). A muted channel never wakes your pigeon: a mention there stays an ordinary chat message you can read, and creates no request. Requests already queued from that channel wait, even if prepared, and a draft from it is never sent, not even on approve (`channel_muted`). Unmuting lets queued requests continue while they are within the 15-minute window; mentions sent while the channel was muted never become requests afterwards. A draft that was already running when you muted finishes, but is held for your review rather than sent automatically. Mute is not a kill switch; `ask_pause` stops running work. Muting `#general` uses the room ID. The setting is per device, persists across restarts and survives rebinding; it is never sent to the room, and the asker gets no receipt for a muted mention. Inbox entries include their `channel` ID and `channel_muted`.
- `autonomy_get`: optional `room`. Returns each bound room's `level`, `rules`, `holds`, `stepped_down` and `provider_cleared`, plus `paused`, `cleared` (provider to version), `sent_last_hour` and `cap_per_hour`.
- `autonomy_set`: `room` with `level` (`"ask"`, `"draft"` or `"auto"`) and/or `rules` (array, at most 16, of `{effect:"allow"|"ask"|"deny", who:"trusted"|"member"|<member ID>, contains:[words]}`). Any change resets holds and cancels automatic drafts in progress. Rebinding the room sets it back to `ask` with no rules.
- `autonomy_provider`: `provider,enabled` (boolean). Enabling requires `accept:true`, an installed and signed-in provider, and a detectable version; the clearance lapses when that version changes. Inbox rows carry `held`, the reason an automatic draft waited for the owner. See [pigeon permissions](pigeon-permissions.md#letting-your-pigeon-answer-on-its-own).

Only a root question wakes a pigeon. A human reply never enters anyone's request queue, even when it carries `target`; the target still sees the mention. Each question has at most one pigeon answer or `ask_status` receipt. People's replies do not use up that slot.

The daemon keeps bounded, private mention memory in its local request state. Future provider requests can receive recent questions and approved answers from the same room and channel, plus older topic snippets. Secret-like questions and answers are excluded. Memory is not sent to the room; clearing a room binding or changing access to an assigned project clears that room's memory.

When you reply to a teammate's question that is pending in your own queue (queued, drafting or waiting for review), your daemon cancels that request: the draft is discarded, nothing is published and no receipt is sent. `ask_inbox` then shows its status as `cancelled`. Only a direct reply to the question ID counts. A request that is already publishing is not cancelled, but room storage refuses a pigeon answer to a question you have already answered yourself.

For a sent question, show a pending check until a matching reply arrives. Match on room, `reply_to == question.id`, `author == question.target`, and a `kind` of `pigeon` or `ask_status`; a human reply from the target is an answer in person and also settles the check. An approved answer has `kind:"pigeon"`. A signed `kind:"ask_status"` receipt contains only `text:"declined"` or `text:"failed"` and is routed to the original asker rather than broadcast. The routing host processes and stores this metadata; it is not hidden from the host. Never treat a receipt as a message to an agent. If there is no result after the 15-minute review window, show that the request expired rather than presuming approval or a provider failure.

## Board

A private, owner-only board of goals and their progress. Nothing here is sent to a room. GitHub goals are read with the owner's signed-in `gh` CLI (`gh api`, read only, no prompts). The daemon rechecks them at most every 5 minutes, and only while a client asks for the board; it never calls a model.

- `board`: returns `goals`, `lanes` (items per goal, with `error` when a goal could not be read), `progress` (per lane and `overall`), `kanban` (open, in progress and done, done capped at the 50 newest), `activity` (30 newest changes), `fetched_at`, `refreshing` and `stale_after`. A stale board starts one background check.
- `board_refresh`: checks GitHub and roadmap files now, then returns the same view.
- `board_add`: `source` is `milestone` (`repo`,`milestone` title), `label` (`repo`,`label`), `repo` (`repo`, every issue), `project` (`owner`,`number` as a string; needs `gh auth refresh -s read:project`), `file` (`path` to a Markdown checklist; owner socket and CLI only) or `list` (kept in Pigeon). Optional `name`. Up to 20 goals.
- `board_remove`: `goal`. `board_item`: `goal`,`text` adds to a list. `board_check`: `goal`,`item`,`state` (`open`, `in_progress`, `done` or `delete`) for list items. `board_rename`: `goal`,`item`,`text` changes a list item's title.
- `board_metrics`: `goal`, `metrics` (comma list of `percent`, `closed`, `finish`, `prs`, `blocked`, `quiet`, or `default`) picks what a lane shows. The `board` view's `metrics` holds, per lane: `show`, `closed` (6 weekly counts), `finish`, `prs` (open pull requests, GitHub milestone, label and repo goals only), `blocked` (items labeled blocked) and `quiet` (open items unchanged for 14 days), each `blocked` and `quiet` with up to 5 items.
- `board_guess`: `goal`, `text` (up to 80 characters, empty clears) stores a person's own date guess beside the estimate. It is shown as a guess, never as an estimate.

### Agent-built board

Off by default. The owner's own provider designs a board from a bounded summary of the owner's board (goal and lane names, item titles, states and labels; no links, paths or assignees). It returns a declarative spec (title, up to 8 lanes with goal, state, label and text filters, grouping by state or label, metrics, up to 5 notes) that the daemon validates strictly and renders from the board's own data.

- `agent_board`: settings, `runs_per_day`, `sends`, `unattended` (whether timed runs go without the owner right now), `unattended_on` (the board's own switch), `provider_cleared` (the autonomy clearance for this provider), `pending`, `paused`, `next_at`, `board` (the rendered design), `changed` and the 10 newest `runs`.
- `agent_board_set`: any of `provider`, `every` (20, 30, 60, 120, 240 or 480 minutes), `instruction` (up to 500 characters) and `enabled`. Turning it on, or changing `every` while on, needs `accept` equal to the current `runs_per_day`, otherwise `confirm_quota`. `enabled: false` always works. `unattended: true` lets timed runs go without the owner and needs the same `accept`; it resets when the provider changes. `unattended: false` always works.
- `agent_board_run`: the owner runs it now; `force` redoes it even when nothing changed.

Timed runs happen only while the daemon runs, skip when the board's fingerprint is unchanged, stop while asks are globally paused, and go without the owner only when both owner switches are on: the board's `unattended` and the autonomy clearance for that provider at its installed version (`autonomy_provider`). Otherwise a timed run leaves `pending` set for the owner. Three failures in a row turn the schedule off (`paused: failed_3_times`). This is the one opt-in exception to SPEC section 9's no idle model polling.

### Team board

Per room, and nothing is shared until the owner picks goals. Settings and what was last posted are stored in `team-board.json` in the Pigeon home, readable only by the owner.

- `team_share_view` (`room`): the room's `level` (`off`, `counts` or `items`), picked `goals`, `summary_mode` (`never`, `ask` or `allow`), the approved `summary`, any `proposed` summary waiting for the owner, the board's `available` goals, and `preview`: the exact `update` this room would get and its size in `bytes`.
- `team_share` (`room`, any of `level`, `goals` as a comma list of goal ids, at most 10, and `summary`). Setting `summary` to `never` clears any summary.
- `team_summary` (`room`, `text` up to 280 characters; empty clears). Needs summaries on for the room.
- `team_summary_review` (`room`, `decision` `approve` or `decline`): the agent board's notes, held when the room's mode is `ask`. With `allow` they replace the summary directly.
- `team_board` (`room`): teammates' updates, newest first, with `age_secs` and `stale` after an hour, and `totals` from fresh updates only.

Posting: when a room's update changes, the daemon hands it to the room store within a minute (at once after a share change). An unchanged board is posted again after 30 minutes so teammates can tell quiet from stale. Turning sharing off posts one withdrawal (no goals), which hides you from teammates' boards. Each post is signed with this device's room key and rides along with the room sync to the host, which keeps only each member's newest post and passes it on to other native members. Board posts never enter the chat history, never wake a pigeon, and are not sent to browser guests or to peers on protocol 2. A removed member's board is no longer served. While the host is offline, boards wait for it; members do not pass them to each other directly.

An update holds, per picked goal, its name and counts (total, done, in progress, blocked), with `items` also the open item titles and states (at most 20 per goal, the rest counted in `more`). It has no links, numbers, labels, assignees or paths, and stays under 3800 bytes by dropping titles first. Making it calls no model.

The estimated finish is a range, never one date. It uses the items closed in the last 21 days and needs at least 10 of them, otherwise its `status` is `not_enough_history`. The weekly rate is spread by ±1.5/√n, and items with a `size:` or `points:` label count by size. A range past two years reads `beyond_horizon`. Nothing here calls a model.

A roadmap file uses headings as lanes and checklist lines as items: `- [ ]` open, `- [/]` or `- [~]` in progress, `- [x]` done. An open GitHub issue counts as in progress when it has an assignee or a label such as `in progress`, `wip` or `in review`. The board is stored in `board.json` and `board-cache.json` in the Pigeon home, readable only by the owner.

## Usage and stats

Owner-only and off by default. The daemon reads local token and model records from Claude Code transcripts, Codex rollouts, Antigravity conversations and the OpenCode database. The usage report excludes message text. Costs estimate published API prices. Unknown rates remain unpriced.

- `usage` with `quotas: true` checks sign-in for enabled providers and returns their confirmed IDs in `signed_in`. The workspace requests this when opened, when usage settings change and on manual refresh. Ordinary reports reuse the daemon’s latest snapshot. There is no periodic quota check.
- Claude and Codex use unexpired local default-account session and weekly readings from Orca’s `orca-usage-readings.json`. Codex log readings compete by timestamp. Antigravity’s signed-in `agy usage --json` command can contact its provider. Pigeon converts the primary pool’s remaining fraction to percent used. No model turn runs and nothing is shared with rooms.

- `usage`: optional `offset` (seconds east of UTC, for day labels), `days` (1 to 30, default 14), `refresh`, `range` (`24h`, `7d`, `30d` or `90d`) and `provider` (`claude`, `codex`, `antigravity` or `opencode`). Off: `{"enabled":false,"settings":…}`. On, the existing fields remain unchanged. When `range` is supplied, `range` contains `name`, Unix second `start` and `end`, oldest-first `buckets` with per-provider token/cost/session cells, `providers` sorted by token total with share, `totals` (including cache savings where priced), and `models` sorted by token total. `24h` has 24 hourly buckets; other ranges use local days based on `offset`. The optional provider filters only this range data. The existing report also returns `today`, `week`, `days`, `hours`, `models`, `block` (the current 5-hour block with cost per hour and a projection), `limits` (each provider's own rate-limit windows as last reported here), `sessions`, `alerts`, `asks`, `otel`, `files` and `truncated`.
- `usage_set`: any of `enabled`, `claude`, `codex`, `antigravity`, `opencode` (booleans) and `limit_alert` (50 to 100, default 80). Settings are kept in `usage.json`, readable only by the owner.
- `usage_otel` (owner socket and CLI only): `enabled`, optional `port` (default 4319) and `new_token`. Starts a receiver on `127.0.0.1` that takes OTLP/HTTP JSON at `POST /v1/metrics` with `Authorization: Bearer TOKEN`, keeps only `claude_code.*` metrics by hour for 35 days in `usage-otel.json`, and returns the environment for Claude Code. The token never appears in `usage` or in the web view.
- `ask_stats`: teammate ask counts for the last 7 UTC days (`asked`, `drafted`, `sent`, `automatic`, `declined`, `failed`, `average_draft_secs`, `failure_percent`, and `alert` once 4 or more asks finished and a quarter failed). Counts only; no question or answer text.
