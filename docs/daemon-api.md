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
| `send` | `room?,text,target?` | Stored message. Only shared rooms allow a target member ID. |
| `tail` | `room?,limit?` | Messages oldest first, default last 50. Use 1 to 100. |
| `subscribe` | `room?` | Continuous events, described below. |
| `rooms` | none | Shared room summaries. |
| `members` | `room` | One summary: `{id,name,state,owner,mine,members,pending}`; mine is the local device ID. |
| `invite` | `room?,name?` | `{room,link}`. Omit room to create a room. Treat the link as private. |
| `join` | `link` | `{room,state}`; pending until the host approves. |
| `approve`, `decline`, `remove` | `room,member` | Host action: `{room,member,state}`. Use the member ID, not the display name. |

Omitting the room for a message selects `local`, a private notebook outside all peer outboxes. Notes persist in SQLite, with a 32 KiB body limit. Shared room messages have a 4096-byte limit and fewer than 16 newlines. IDs and authors are opaque strings; times are Unix seconds. Never supply `kind`, `reply_to`, `author`, `local_name`, `mine` or `delivered`. A shared message can carry `target` or `reply_to`; absent values may be null. A pigeon answer references the question ID via `reply_to`. Delivery means local persistence in the notebook or host acceptance in a shared room, **not** that someone read the message.

### Live events

1. Send `{"op":"subscribe","room":"local"}`. Wait for the first status frame to establish the subscription.
2. Request a tail snapshot on a separate connection, then merge events by room and message ID. A message may appear in both.
3. Each event arrives in the normal success envelope. Example data:

```json
{"event":"status","state":"running","name":"Mina","pid":4271}
{"event":"message","message":{"id":"2","room":"local","text":"Next","at":1800000001,"mine":true,"delivered":true,"kind":"human","author":"local","name":"Mina"}}
```

A shared-room status contains `room,state,members,pending`; a `delivery` event updates an existing message by ID. Status repeats roughly every ten seconds. A final `stopping` status, EOF or an error ends the subscription. On reconnect, repeat the snapshot procedure. If a burst outruns the shared stream's 200-row comparison window, `resync_required` signals lost overlap; this stream is not an archive.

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

## Roadmap board

A private, owner-only board of goals and their progress. Nothing here is sent to a room. GitHub goals are read with the owner's signed-in `gh` CLI (`gh api`, read only, no prompts). The daemon rechecks them at most every 5 minutes, and only while a client asks for the board; it never calls a model.

- `board`: returns `goals`, `lanes` (items per goal, with `error` when a goal could not be read), `progress` (per lane and `overall`), `kanban` (open, in progress and done, done capped at the 50 newest), `activity` (30 newest changes), `fetched_at`, `refreshing` and `stale_after`. A stale board starts one background check.
- `board_refresh`: checks GitHub and roadmap files now, then returns the same view.
- `board_add`: `source` is `milestone` (`repo`,`milestone` title), `label` (`repo`,`label`), `repo` (`repo`, every issue), `project` (`owner`,`number` as a string; needs `gh auth refresh -s read:project`), `file` (`path` to a Markdown checklist; owner socket and CLI only) or `list` (kept in Pigeon). Optional `name`. Up to 20 goals.
- `board_remove`: `goal`. `board_item`: `goal`,`text` adds to a list. `board_check`: `goal`,`item`,`state` (`open`, `in_progress`, `done` or `delete`) for list items.
- `board_metrics`: `goal`, `metrics` (comma list of `percent`, `closed`, `finish`, `prs`, `blocked`, `quiet`, or `default`) picks what a lane shows. The `board` view's `metrics` holds, per lane: `show`, `closed` (6 weekly counts), `finish`, `prs` (open pull requests, GitHub milestone, label and repo goals only), `blocked` (items labeled blocked) and `quiet` (open items unchanged for 14 days), each `blocked` and `quiet` with up to 5 items.
- `board_guess`: `goal`, `text` (up to 80 characters, empty clears) stores a person's own date guess beside the estimate. It is shown as a guess, never as an estimate.

### Agent-built board

Off by default. The owner's own provider designs a board from a bounded summary of the owner's board (goal and lane names, item titles, states and labels; no links, paths or assignees). It returns a declarative spec (title, up to 8 lanes with goal, state, label and text filters, grouping by state or label, metrics, up to 5 notes) that the daemon validates strictly and renders from the board's own data.

- `agent_board`: settings, `runs_per_day`, `sends`, `unattended` (whether the provider may run without the owner), `pending`, `paused`, `next_at`, `board` (the rendered design), `changed` and the 10 newest `runs`.
- `agent_board_set`: any of `provider`, `every` (20, 30, 60, 120, 240 or 480 minutes), `instruction` (up to 500 characters) and `enabled`. Turning it on, or changing `every` while on, needs `accept` equal to the current `runs_per_day`, otherwise `confirm_quota`. `enabled: false` always works.
- `agent_board_run`: the owner runs it now; `force` redoes it even when nothing changed.

Timed runs happen only while the daemon runs, skip when the board's fingerprint is unchanged, stop while asks are globally paused, and use only providers cleared for unattended use; an approval-only provider leaves `pending` set for the owner. Three failures in a row turn the schedule off (`paused: failed_3_times`). This is the one opt-in exception to SPEC section 9's no idle model polling.

### Team board

Per room, and nothing is shared until the owner picks goals. Settings and received updates are stored in `team-board.json` in the Pigeon home, readable only by the owner.

- `team_share_view` (`room`): the room's `level` (`off`, `counts` or `items`), picked `goals`, `summary_mode` (`never`, `ask` or `allow`), the approved `summary`, any `proposed` summary waiting for the owner, the board's `available` goals, and `preview`: the exact `update` this room would get and its size in `bytes`.
- `team_share` (`room`, any of `level`, `goals` as a comma list of goal ids, at most 10, and `summary`). Setting `summary` to `never` clears any summary.
- `team_summary` (`room`, `text` up to 280 characters; empty clears). Needs summaries on for the room.
- `team_summary_review` (`room`, `decision` `approve` or `decline`): the agent board's notes, held when the room's mode is `ask`. With `allow` they replace the summary directly.
- `team_board` (`room`): teammates' updates, newest first, with `age_secs` and `stale` after an hour, and `totals` from fresh updates only.

An update holds, per picked goal, its name and counts (total, done, in progress, blocked), with `items` also the open item titles and states (at most 20 per goal, the rest counted in `more`). It has no links, numbers, labels, assignees or paths, and stays under 3800 bytes by dropping titles first. Making it calls no model.

The estimated finish is a range, never one date. It uses the items closed in the last 21 days and needs at least 10 of them, otherwise its `status` is `not_enough_history`. The weekly rate is spread by ±1.5/√n, and items with a `size:` or `points:` label count by size. A range past two years reads `beyond_horizon`. Nothing here calls a model.

A roadmap file uses headings as lanes and checklist lines as items: `- [ ]` open, `- [/]` or `- [~]` in progress, `- [x]` done. An open GitHub issue counts as in progress when it has an assignee or a label such as `in progress`, `wip` or `in review`. The board is stored in `board.json` and `board-cache.json` in the Pigeon home, readable only by the owner.

## Usage and stats

Owner-only and off until turned on. The daemon reads token counts, model names and times from the Claude Code transcripts (`CLAUDE_CONFIG_DIR`, or `~/.claude/projects` and `~/.config/claude/projects`) and Codex rollouts (`CODEX_HOME` or `~/.codex`, `sessions` and `archived_sessions`) already on this machine, read only. It never keeps message text, calls no model and sends nothing to a room or elsewhere. Files are read again at most once a minute, and only the lines added since the last read. Costs are an estimate at Anthropic API prices (December 2026 table); Codex and unknown models show tokens without a price. Pro and Max plans are not billed per token.

- `usage`: optional `offset` (seconds east of UTC, for day labels), `days` (1 to 30, default 14) and `refresh`. Off: `{"enabled":false,"settings":…}`. On: `today`, `week`, `days`, `hours`, `models`, `block` (the current 5-hour block with cost per hour and a projection), `limits` (each provider's own rate-limit windows as last reported here, with `elapsed_percent` and `pace`: `ahead`, `on`, `under` or `reset`), `sessions` (8 most recent, with context fill), `alerts` (`limit`, `cost_spike` when today is over twice the 7-day average and at least $1, `context` at 85% fill), `asks` (as `ask_stats`), `otel` (Claude Code metric totals when the receiver is on), `files` and `truncated`.
- `usage_set`: any of `enabled`, `claude`, `codex` (booleans) and `limit_alert` (50 to 100, default 80). Settings are kept in `usage.json`, readable only by the owner.
- `usage_otel` (owner socket and CLI only): `enabled`, optional `port` (default 4319) and `new_token`. Starts a receiver on `127.0.0.1` that takes OTLP/HTTP JSON at `POST /v1/metrics` with `Authorization: Bearer TOKEN`, keeps only `claude_code.*` metrics by hour for 35 days in `usage-otel.json`, and returns the environment for Claude Code. The token never appears in `usage` or in the web view.
- `ask_stats`: teammate ask counts for the last 7 UTC days (`asked`, `drafted`, `sent`, `automatic`, `declined`, `failed`, `average_draft_secs`, `failure_percent`, and `alert` once 4 or more asks finished and a quarter failed). Counts only; no question or answer text.
