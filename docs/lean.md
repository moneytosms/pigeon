# Pigeon on Linux and macOS

## Install and start

Use the **Package v0.9 candidates** artifact for your OS and CPU from a trusted commit.
Extract the outer Actions download; leave the inner ZIPs and SHA-256 files next
to `install.py`. From that folder, run **one** of these as your normal user
with Python 3.9 or newer:

```sh
python3 install.py desktop --from-dir . --launch
```

```sh
python3 install.py lean --from-dir . --launch
```

Desktop includes the daemon, browser UI, CLI and TUI. On Linux, the desktop
needs GTK 3 and WebKitGTK 4.1 (on Ubuntu 24.04, `libwebkit2gtk-4.1-0`).
Lean is one executable with no desktop, webview or Node requirement. The linked Unix candidates cover Ubuntu x64 and Apple silicon macOS. Windows preview does not offer this daemon-based install path.
These are unsigned candidates. Only install artifacts you trust; checksums
detect broken downloads, not a compromised publisher. Do not bypass OS security
warnings. No public release is required to try a local candidate.

The installer verifies each ZIP before replacing a managed build. It will not
replace an unrelated `pigeon` command. Put `$HOME/.local/bin` on PATH or use it
explicitly. Reopen with `pigeon-desktop`, `pigeon tui` or, with Desktop installed,
`pigeon web` for a local browser window. Ctrl+C in the launching terminal stops
the web server. Never forward its private browser URL as an invite.

A copy installed from a published release updates itself with
`pigeon update` (`pigeon update --check` only reports). For a CI artifact, close
your clients, then run from the extracted **new** artifact to upgrade or from
either artifact to uninstall:

```sh
python3 install.py upgrade --from-dir .
python3 install.py uninstall
```

Both stop the managed daemon and leave `~/.pigeon` intact, including private
identity, rooms and messages. Keep it private (0700); its local files are not
a substitute for disk encryption. If using an absolute `PIGEON_HOME`, export
the same path for every client and the installer. After a corresponding
GitHub release exists, omitting `--from-dir .` fetches the ZIP and checksum
from Releases; `--version vX.Y.Z` pins a published tag. A missing release or
checksum is a hard failure.

## Start a conversation

1. Run `pigeon tui` and choose your name. The initial **local** timeline stays
   on this machine. Use **F9** there to create a shared room and display a
   private invitation. Share it with one friend and keep the host daemon online.
   If it goes offline, members [deliver directly](host-offline.md) for up to an hour.
2. Your friend opens **F3** and pastes the link. In that shared room, use
   **F7** to inspect the request, then **A** to approve or **D** to decline.
   Check the short member ID with the person, especially for duplicate names.
   Opening the link in a browser opens the guest page when deployed; use F3 for native access.
3. **F4** switches rooms. Write a message and press **Enter**. Shift+Enter
   (when recognized) or Ctrl+J adds a line. Your messages align right.
   Page Up/Down scroll, Esc cancels, F2 changes your name and F1 shows help.
4. To ask a teammate, type **@** in an empty composer or press **F5**, choose
   their device, then enter the question. Pasted `@name` text alone never
   triggers an agent. Questions and published replies are visible to the room.
5. To answer with your own project, first run `pigeon providers`, then bind a
   local folder using the CLI below. Open **F6** in the room to select a
   request. Ctrl+G authorizes preparing a draft when required. Reopen F6 when
   ready, review the private draft, edit it and press Ctrl+S to publish or
   Ctrl+D to decline. F8 allows or revokes trust for the selected member
   (Ctrl+T / Ctrl+D). Trust cannot override provider restrictions. F10 then
   Ctrl+P pauses all automatic replies; Ctrl+R resumes them.
6. Ctrl+C closes the TUI, not your daemon. Use `pigeon daemon stop` to go offline.

## Script the same actions

Build from source with `cargo build --locked -p pigeon-cli` and use
`target/debug/pigeon`, or use the installed command below. Substitute IDs
from the JSON responses. The host and guest run their respective commands
on their own devices. Prefer F3 for secrets: command arguments may be stored
in history or visible to other processes.

```sh
pigeon name Mira
pigeon --json invite --name Sprint                    # link expires in 24h
pigeon --json invite --room "$ROOM" --expires 30m     # 5m to 7d: 30m, 2h, 7d
pigeon --json join "$LINK"                            # guest
pigeon --json rooms
pigeon --json members --room "$ROOM"
pigeon approve --room "$ROOM" "$MEMBER"              # host
pigeon send --room "$ROOM" "Ready to test"
pigeon --json tail --room "$ROOM" --limit 20 --follow
pigeon search friday lunch                          # notes and rooms, newest first
```

An invite works once and expires after 24 hours unless `--expires` sets
another lifetime from 5 minutes to 7 days. Creating a new invite for a room
replaces the previous one. The host declines an expired invite like a wrong
one; `join` refuses a clearly stale link with `invite_expired`.

A room lasts until its host ends it. To give it an end time, create it with
`invite --name Sprint --ends 24h` (or `48h`, `7d`). The host can then run
`extend --room "$ROOM" --ends 24h` before it passes, `rename --room "$ROOM"
"New name"`, or `end --room "$ROOM" --confirm "$ROOM"`. A member runs
`leave --room "$ROOM" --confirm "$ROOM"`. Ending, expiry and leaving delete
that room's messages from each device that hears about it; the room stays
listed as `ended` or `left`.

Channels (the host edits; everyone reads and posts):

```sh
pigeon channels --room "$ROOM"
pigeon --json channel create --room "$ROOM" --category Build frontend   # host
pigeon channel rename --room "$ROOM" frontend web                       # host, same ID
pigeon channel move --room "$ROOM" web 1                                # host, 1 = top
pigeon channel category --room "$ROOM" web                              # host, clear label
pigeon channel topic --room "$ROOM" web "Login page and session flow"   # host
pigeon channel context --room "$ROOM" web repository web-app            # host
pigeon send --room "$ROOM" --channel web "Login page is up"
pigeon --json tail --room "$ROOM" --channel "#web" --limit 20
pigeon pin --room "$ROOM" --channel web "$MESSAGE"                      # host
pigeon pins --room "$ROOM" --channel web
pigeon channel archive --room "$ROOM" web                               # host, read-only
pigeon channel mute --room "$ROOM" web            # any member, your pigeon only
pigeon channel unmute --room "$ROOM" web
```

Context fields are `purpose`, `repository`, `workstream`, `conventions` and
`owners`; omit the text to clear one. Topics and context are shown as text
and never reach an agent as instructions. `--channel` takes a channel ID or
name. Without it, send and tail use `#general` and every channel
respectively. A member sees the host's latest
channel list after its next sync.

Muting a channel is local: your pigeon takes no requests and sends nothing
there until you unmute it, and mentions there still show up as messages.
Nobody else in the room can tell.

To use [your own relay](self-hosted-relay.md) before sending invites:

```sh
pigeon relay add https://relay.example.org
pigeon relay only on                                  # default: no direct addresses
pigeon --json relay
```

```sh
pigeon --json providers
pigeon bind --room "$ROOM" --provider codex --project "$PWD"
# Or select existing projects created in Your pigeon
pigeon bind --room "$ROOM" --provider codex --projects "API,Web UI"
pigeon --json settings --room "$ROOM"
pigeon send --room "$ROOM" --target "$MEMBER" "Where are the tests?"
pigeon send --room "$ROOM" --reply-to "$MESSAGE" "In crates/rooms"  # reply in person
pigeon --json inbox --room "$ROOM"                    # recipient
pigeon review "$REQUEST" prepare                     # if checking
pigeon --json inbox --room "$ROOM"                    # inspect draft
pigeon review "$REQUEST" approve "Edited reply"      # or decline
pigeon trust --room "$ROOM" "$MEMBER" off
pigeon pause on                                       # every room
pigeon pause --room "$ROOM" on                        # this room only
pigeon --json log --room "$ROOM"                      # automatic replies
pigeon clear --room "$ROOM"                           # forget its pigeon state
```

Your board, private to you:

```sh
pigeon board add milestone you/app "Milestone 1"     # also: label, repo, project, file, list
pigeon board                                         # progress; or kanban, lanes, activity
pigeon board add list Today
pigeon board item Today "Write the release notes"
pigeon board check Today 1 done
pigeon board metrics                                 # per-lane metrics with an estimated finish range
pigeon board metrics Today percent,finish,blocked    # pick what a lane shows
pigeon board guess Today "before the March demo"     # your own guess, shown apart from the estimate
pigeon board agent describe "what to do next and what is stuck"
pigeon board agent run codex                         # your agent designs the board once
pigeon board agent on claude --every 60              # shows the run count; add --yes to turn on
pigeon board agent unattended on --yes               # timed runs go without you (needs pigeon autonomy provider claude on)
pigeon board agent off
pigeon board team ROOM                               # what you share with a room, and what teammates share
pigeon board team ROOM share counts --goals Today    # nothing is shared until you pick goals
pigeon board team ROOM share items --summary ask     # open item titles too; agent notes wait for you
pigeon board team ROOM approve
pigeon --json board
```

Usage is off by default. Enable it to read local Claude Code, Codex, Antigravity and OpenCode records. Costs are estimates at API list prices.

```sh
pigeon usage on
pigeon usage                                         # today, 7 days, 5-hour block, limits, alerts
pigeon usage alert 90                                # warn at 90% of a limit window
pigeon usage otel on                                 # prints the env that sends Claude Code's metrics here
pigeon --json usage
```

The coding agents on this computer, private to you (see [watch.md](watch.md)):

```sh
pigeon watch setup claude                            # prints the hook JSON; Pigeon never edits agent config
pigeon watch                                         # needs you, working, your turn, finished
pigeon watch name claude:SESSION "Docs bot" --sprite owl
pigeon watch forget finished
```

How far your pigeon goes on its own in a room (see [pigeon-permissions.md](pigeon-permissions.md)):

```sh
pigeon autonomy --room "$ROOM"                       # ask (default), draft or auto
pigeon autonomy --room "$ROOM" draft                 # it drafts, you send
pigeon autonomy provider claude on                   # a provider may run with nobody watching
```

For your **own** provider, not a room participant:

```sh
pigeon --json sessions --provider codex --project "$PWD"
pigeon --json query --provider codex --project "$PWD" --session-id "$SESSION" "What changed?"
pigeon --json ask --provider codex --project "$PWD" "How are tests run?"
```

Provider availability, login and session support depend on the installed
provider. Use `--request-id ID` with ask or query to cancel from another
terminal using `pigeon cancel ID`. Use `--` before literal text beginning
with a dash. See `pigeon help` for the complete command list and
`pigeon help COMMAND` (or `pigeon COMMAND --help`) for one command's usage and
an example. `pigeon --version` prints the version.

`--room` takes a full room ID, a unique ID prefix of at least four characters
or an exact room name (case-insensitive), so `pigeon tail --room Sprint` works.
An unknown or ambiguous name is a usage error that lists the matches. Scripts
should keep passing full IDs. Member IDs are always exact.

Without `--json`, common commands print short readable summaries, and known
daemon error codes are explained with a next step. The JSON output below is
unchanged.

### Output contract

- Exit **0**: success. With `--json`, stdout is one line
  `{"ok":true,"data":...}`. Send returns a message; tail returns an array of
  messages (oldest first, limit 1 to 100); search returns matching messages
  newest first, each with `room_name` (limit 1 to 50, default 20); providers and sessions return arrays;
  a completed provider question has an `answer` field.
- Exit **1**: operation failed, for example when a provider is unavailable.
  Exit **2**: usage error. With `--json`, errors use stderr:
  `{"ok":false,"error":"..."}`. Never rely on human error wording.
- `tail --follow` emits the initial array, then one JSON envelope per event.
  A status event is not a message. For message events use `data.message.id`
  to deduplicate. A pending send is not a delivery receipt.
- Interactive TUI, web and foreground daemon modes reject `--json`.
  `daemon status` and `daemon stop` never launch a new daemon.
