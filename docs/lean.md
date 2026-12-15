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

Close your clients, then run from the extracted **new** artifact to upgrade or
from either artifact to uninstall:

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
pigeon --json invite --name Sprint
pigeon --json join "$LINK"                            # guest
pigeon --json rooms
pigeon --json members --room "$ROOM"
pigeon approve --room "$ROOM" "$MEMBER"              # host
pigeon send --room "$ROOM" "Ready to test"
pigeon --json tail --room "$ROOM" --limit 20 --follow
```

```sh
pigeon --json providers
pigeon bind --room "$ROOM" --provider codex --project "$PWD"
pigeon --json settings --room "$ROOM"
pigeon send --room "$ROOM" --target "$MEMBER" "Where are the tests?"
pigeon --json inbox --room "$ROOM"                    # recipient
pigeon review "$REQUEST" prepare                     # if checking
pigeon --json inbox --room "$ROOM"                    # inspect draft
pigeon review "$REQUEST" approve "Edited reply"      # or decline
pigeon trust --room "$ROOM" "$MEMBER" off
pigeon pause on
pigeon --json log --room "$ROOM"                      # automatic replies
```

Your roadmap board, private to you:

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
pigeon board agent run                               # your agent designs the board once
pigeon board agent on claude --every 60              # shows the run count; add --yes to turn on
pigeon board agent off
pigeon board team ROOM                               # what you share with a room, and what teammates share
pigeon board team ROOM share counts --goals Today    # nothing is shared until you pick goals
pigeon board team ROOM share items --summary ask     # open item titles too; agent notes wait for you
pigeon board team ROOM approve
pigeon --json board
```

Your usage, from the Claude Code and Codex logs on this machine (off until you turn it on; costs are estimates at API prices):

```sh
pigeon usage on
pigeon usage                                         # today, 7 days, 5-hour block, limits, alerts
pigeon usage alert 90                                # warn at 90% of a limit window
pigeon usage otel on                                 # prints the env that sends Claude Code's metrics here
pigeon --json usage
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
with a dash. See `pigeon --help` for the complete command list.

### Output contract

- Exit **0**: success. With `--json`, stdout is one line
  `{"ok":true,"data":...}`. Send returns a message; tail returns an array of
  messages (oldest first, limit 1 to 100); providers and sessions return arrays;
  a completed provider question has an `answer` field.
- Exit **1**: operation failed, for example when a provider is unavailable.
  Exit **2**: usage error. With `--json`, errors use stderr:
  `{"ok":false,"error":"..."}`. Never rely on human error wording.
- `tail --follow` emits the initial array, then one JSON envelope per event.
  A status event is not a message. For message events use `data.message.id`
  to deduplicate. A pending send is not a delivery receipt.
- Interactive TUI, web and foreground daemon modes reject `--json`.
  `daemon status` and `daemon stop` never launch a new daemon.
