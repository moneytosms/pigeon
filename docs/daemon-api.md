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

## Connect

Default directory: `$HOME/.pigeon`. To isolate a profile, set `PIGEON_HOME` to a short absolute path beneath a trusted parent. Use the same value in each client. The directory is private (0700); the Unix stream socket `daemon.sock` and singleton lock `daemon.lock` are private (0600). Linux also checks the connecting UID. Directory and socket must belong to the effective user; unsafe paths are rejected, not silently repaired. Any process running as this user is inside the trust boundary. Do not expose the socket through a network proxy or forward arbitrary JSON from a renderer or peer.

Open **one connection per request**. Send a UTF-8 JSON object and one LF byte. Read one LF-terminated reply, or keep reading for `subscribe`. Maximum frame sizes, including LF: request 256 KiB, response 8 MiB. Clients should bound reads and retry only safe operations. A disconnected sender may already have committed its message.

```json
{"op":"send","room":"local","text":"Can we ship?"}
{"ok":true,"data":{"room":"local","id":"1","author":"local","name":"Mina","at":1800000000,"mine":true,"kind":"human","text":"Can we ship?","delivered":true}}
```

An unsuccessful reply has no data: `{"ok":false,"error":"invalid"}`. Error codes include `invalid_frame`, `invalid_json`, `unsupported`, `invalid`, `too_large`, `busy`, `cancelled`, `not_found`, `name_required`, `room_unavailable` and `provider_unavailable`. Treat unknown codes as failures. The Rust helpers in `crates/daemon/src/ipc/client.rs` unwrap the envelope. Pass an absolute path to the trusted CLI binary to `ensure`.

## Messages and rooms

Every request includes `op`. A question mark after a field below marks it optional, not part of its name.

| Operation | Fields | Reply data |
|---|---|---|
| `status` | none | `{pid,name}`. Empty name means setup is needed for shared rooms. |
| `profile` | `name?` | Read or set the display name; returns status. |
| `stop` | none | `{stopping:true}`. The Rust client waits for socket retirement. |
| `send` | `room?,text,target?,channel?` | Stored message. Only shared rooms allow a target member ID or a channel. |
| `tail` | `room?,limit?,channel?` | Messages oldest first, default last 50. Use 1 to 100. With `channel`, only that channel. |
| `subscribe` | `room?` | Continuous events, described below. |
| `rooms` | none | Shared room summaries. |
| `members` | `room` | One summary: `{id,name,state,owner,mine,members,pending}`; mine is the local device ID. |
| `invite` | `room?,name?` | `{room,link}`. Omit room to create a room. Treat the link as private. |
| `join` | `link` | `{room,state}`; pending until the host approves. |
| `approve`, `decline`, `remove` | `room,member` | Host action: `{room,member,state}`. Use the member ID, not the display name. |
| `channels` | `room` | `{room,owner,version,channels}` in display order, described below. |
| `channel_create` | `room,name,category?` | Host action: the new channel. |
| `channel_rename` | `room,channel,name` | Host action: the channel, same ID. |
| `channel_archive` | `room,channel,archived?` | Host action. `archived` defaults to true; false reopens it. |
| `channel_move` | `room,channel,position?,category?` | Host action. Position 1 is the top. An empty category clears it. |
| `channel_topic` | `room,channel?,topic?,purpose?,repository?,workstream?,conventions?,owners?` | Host action: the channel. Absent fields stay; an empty string clears one. |
| `pin`, `unpin` | `room,channel?,message` | Host action: the channel with its `pins`. Repeating either is harmless. |
| `pins` | `room,channel?` | `{room,channel,pins:[{id,message}]}`, oldest pin first. |

Omitting the room for a message selects `local`, a private notebook outside all peer outboxes. Notes persist in SQLite, with a 32 KiB body limit. Shared room messages have a 4096-byte limit and fewer than 16 newlines. IDs and authors are opaque strings; times are Unix seconds. Never supply `kind`, `reply_to`, `author`, `local_name`, `mine` or `delivered`. A shared message can carry `target` or `reply_to`; absent values may be null. A pigeon answer references the question ID via `reply_to`. Delivery means local persistence in the notebook or host acceptance in a shared room, **not** that someone read the message.

### Channels

Every shared room starts with `#general`, whose ID equals the room ID. A channel row is `{id,name,category,archived,general,position,topic,context,pins}`. Wherever a request takes `channel`, pass the stable ID or the current name, with or without `#`, ignoring case; prefer IDs, because names can change. Without `channel`, `send` posts to `#general`, and messages from older peers that carry no channel belong to `#general`. Every message reply includes its resolved `channel` ID. A pigeon reply or request receipt always stays in its question's channel.

Only the room host changes channels. Names are 1 to 32 visible characters without spaces or a leading `#`, unique in the room ignoring case, archived channels included. A category is an optional label of up to 40 characters. A room holds at most 32 channels. `#general` can be renamed but not archived. An archived channel stays readable; the host refuses new posts to it, including posts queued before a member learned of the archive (they appear with `failed:true`).

Each change produces a new version of the room's channel list, signed by the host. Members receive the whole list during their normal sync whenever their version is older, and verify it against the host key in their invite. A member admitted later therefore sees every channel, even though it receives no messages from before its admission. Until a member's first sync, it sees `#general` only. All channels have the same membership; a channel is not private.

A channel can carry a short `topic` and structured `context`: `purpose`, `repository` (a label such as `web-app`, never a local path), `workstream`, `conventions` and `owners`. Each is one line of plain visible text, at most 200 bytes, without leading or trailing spaces. Members display them as text. They are not instructions: no pigeon passes them to a provider, and they never change a binding, trust or any permission. The host can pin up to 50 messages per channel; a pin must name a message the host accepted into that channel, and a private request receipt cannot be pinned. Topics, context and pins travel inside the signed channel list, so a member admitted later receives them. Pins are IDs only: `pins` returns `message:null` for a message this device does not hold, such as one posted before the member was admitted. An archived channel also refuses topic and pin changes.

Channel errors use these codes: `not_owner`, `unknown_channel`, `channel_exists`, `channel_limit`, `channel_archived`, `general_channel`, `invalid_name`, `invalid_category`, `invalid_position`, `invalid_channel`, `invalid_topic`, `invalid_context`, `unknown_message` and `pin_limit`. The `local` notebook has no channels; passing `channel` there is `invalid`.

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
| `ask` | `provider,project,question,request_id?` | `{answer}` from a new project-only question, not session history. |
| `query` | Same as ask plus `session_id` | `{answer}` from an existing session snapshot, without writing a turn into that session. |
| `cancel` | `request_id` | `{cancelled:true}` acknowledges a cancellation request, not completion. |

Use `claude`, `codex`, `opencode` or `agy`. Installation is not proof of authentication. Display sign-in guidance as text, never execute it. A missing capability is an error, not permission to choose a less restricted mode. Only the test adapter allows omitting the project. Pass the absolute path of an existing project directory, not the filesystem root. Questions must contain 1 to 8192 bytes of nonblank text. The daemon admits up to eight concurrent asks/queries and rejects duplicate in-flight IDs. For cancellation, choose a unique 1 to 128 character ID using letters, digits, dot, hyphen or underscore, and keep the original request open. On a **second** connection send `{"op":"cancel","request_id":"example-1"}`. Cancellation applies to Pigeon work, never the user's existing interactive session.

## Teammate requests

A client resolves an explicit mention to a roster member and sends a human message with `room`, `target` (member ID) and `text` (question). Do not treat arbitrary occurrences of @ in prose or code as intent. The following operations run on the **recipient's private socket**. Neither a local project path nor a draft belongs in public room traffic.

- `ask_binding`: `room,provider,project`; use a canonical, absolute project directory. Rebinding clears trusted members. `ask_settings` with `room` reads the private binding, pause state and trusted IDs.
- `ask_inbox`: optional `room`. Use the returned `request_id` in `ask_review` with `decision:"prepare"` to permit drafting, `"decline"` to decline or `"approve"` to publish a reviewed draft. Only approve accepts an optional replacement `text`. Preparing does not approve publication.
- `ask_trust`: `room,member,enabled` (boolean). Trust never overrides an approval-only adapter. `ask_pause`: `paused` (boolean) controls automatic replies. `ask_log` with optional `room` lists sent automatic replies.

For a sent question, show a pending check until a matching reply arrives. Match on room, `reply_to == question.id`, and `author == question.target`. An approved answer has `kind:"pigeon"`. A signed `kind:"ask_status"` receipt contains only `text:"declined"` or `text:"failed"` and is routed to the original asker rather than broadcast. The routing host processes and stores this metadata; it is not hidden from the host. Never treat a receipt as a message to an agent. If there is no result after the 15-minute review window, show that the request expired rather than presuming approval or a provider failure.
