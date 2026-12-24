# Changelog

Notable changes to Pigeon. Versions follow [semantic versioning](https://semver.org/).
The release workflow publishes the entry whose heading matches the tag, so keep
one `## [x.y.z]` heading per release and write it for people installing Pigeon.

## [0.10.0]

Answer your agents from Pigeon. Update with `pigeon update`.

### Added

- **Answer Claude Code's permission prompts from Pigeon.** The Agents page, the
  Mac menu bar and `pigeon watch` show the whole request with Allow and Deny.
  The terminal prompt keeps working too. Requests are never saved.
- **One command connects Claude Code:**
  `claude plugin install pigeon --marketplace moneytosms/pigeon`. If you pasted
  Pigeon's hooks into your settings before, remove them first.
- **Show terminal** brings up the tmux, Herdr or Orca pane an agent runs in.
- **Mac menu bar icon** with the agents that need you. Closing the window now
  keeps Pigeon running there; quit from its menu or with Cmd+Q.

### Fixed

- The Mac app can show system notifications. Allow them once in **Settings ›
  Notifications**. If you update from 0.9 with `pigeon update`, run the install
  command once more first: the 0.9 updater can't set this up.

The known limits listed under 0.9.0 still apply, including no Windows release.
macOS builds are not signed by Apple or notarized: if you use the `.dmg`, allow
the first launch in **System Settings > Privacy & Security > Open Anyway**.

## [0.9.1]

Faster joins, clearer errors and smaller downloads. Update with `pigeon update`.

### Fixed

- **Joining a room is much faster.** The first join could take about 40 seconds
  while the joiner showed as offline, depending on where the host was. In our
  test it dropped from 37 seconds to about 3.5. It helps even if the host is
  still on 0.9.0, as long as the joiner has updated.
- **Joining says what went wrong.** An expired invite, or text that isn't an
  invite link, now gets its own message instead of "Something went wrong" or
  nothing at all.
- **The Agents page shows running agents without a provider sign-in.** Only
  **Ask** needs a provider, and it now links to Settings when none is found.

### Changed

- Smaller downloads: on Apple silicon the lean package goes from 8.0 to 6.0 MB
  and the desktop package from 12.2 to 9.3 MB.
- Pigeon is now open source under MIT or Apache 2.0, whichever you prefer.

The known limits listed under 0.9.0 still apply, including no Windows release.
macOS builds are not signed by Apple or notarized: if you use the `.dmg`, allow
the first launch in **System Settings > Privacy & Security > Open Anyway**.

## [0.9.0]

First tagged build. It is a preview for small teams trying Pigeon together, not
a finished release: see [what still needs field evidence](https://github.com/moneytosms/pigeon/blob/main/docs/release-0.9.md).

### On your own

- **Agent watch:** the **Agents** page (live graph, list and timeline) and
  `pigeon watch` show which coding agents on this computer are working, need
  you, are waiting for your next message or have finished. Agents report
  through hook settings that you merge yourself; hooks send events and ids,
  never prompts. Name agents, pick a sprite and see stuck or looping agents.
  Codex reports finished turns only.
  - Alerts, with an optional sound, when an agent starts to need you
    (`pigeon notify agents|sound on|off`).
  - Estimated cost and tokens per agent, and a total, when usage is on.
  - Pin and tag agents and folders, and group the list by state, folder or
    tag (`pigeon watch pin|unpin|tag`).
  - Pause, stop, message and peek at Claude Code agents from Pigeon, with
    opt-in control hooks (`pigeon watch setup claude --control`).
  - Review the files an agent changed, patch by patch, and send it feedback
    (`pigeon watch changes|diff`).
- **Board:** `pigeon board` and the **Board** page keep milestones, lists and
  lanes, with progress, Kanban, table and activity views and an estimated
  finish range. An optional agent-built board can refresh on a timer you
  turn on.
- **Usage:** `pigeon usage on` reads local Claude Code, Codex, Antigravity and
  OpenCode records for today's and the last 7 days' tokens and estimated cost
  (API list prices). The status bar checks signed-in providers' limits on
  demand.
- **Private dashboard and asks:** query your own sessions across providers,
  privately, with cancellation.
- **Desktop pages:** Agents, Board, Usage, Requests, Settings and Help, with an
  embedded terminal (your login shell) as the default for Ctrl+backtick, or
  your own terminal app.

Nothing in these views leaves your computer.

### With your team

- **Named rooms over Iroh** with signed admission: create a room, share one
  invite, approve who joins, and chat with display names and delivery receipts.
  Invites expire after 24 hours by default; rooms can have an end time.
- **Channels, replies, topics and pins**, unread counts, local search over
  notes and room history, and opt-in alerts for mentions and requests.
- **Host offline:** if the host's machine sleeps or quits, native members keep
  talking directly for up to an hour. Browser guests wait for the host.
- **Self-hosted relays:** point rooms at your own Iroh relays, or make a room
  relay-only.
- **Ask a teammate's Pigeon:** mention a teammate, their Pigeon drafts an answer
  from a project they chose (with read-only Git evidence), and they edit,
  approve or decline it. Questions that look like they ask for secrets go to
  the owner instead of a model.
- **Team board:** share counts for the goals you pick with a room; titles are a
  second opt-in. Needs room protocol 3 on both sides; mismatched builds say so
  instead of going quiet.
- **Browser guest page** for invitees who don't install anything, and an
  **owner web view** of your own daemon on loopback, revoked when you stop it.

### Your rules

- Every room starts at `ask`: nothing goes out without your approval.
  `pigeon autonomy --room ROOM draft` lets your Pigeon prepare drafts on its
  own; `auto` also sends, only within rules you write, past fixed checks it
  can't skip, and only with a provider you cleared
  (`pigeon autonomy provider ID on`).
- Pause or clear your Pigeon per room, or mute it per channel.
- Claude Code, Codex, OpenCode and Antigravity, plus 17 more agents over ACP
  (off until you turn each on). Every provider is approval-only by default.

### Install and update

- **Desktop app and lean CLI/TUI** for Linux (x64, arm64) and macOS (Apple
  silicon, Intel), installed per user with one command and verified by SHA-256:
  `curl -fsSL https://github.com/moneytosms/pigeon/releases/latest/download/install.sh | sh`
  (add `-s -- lean` after `sh` for no desktop). The desktop zip on Linux needs
  GTK 3 and WebKitGTK 4.1.
  `pigeon update` (or `install.py upgrade`) fetches the newest release and does
  nothing if you are already on it. Each client shows a quiet hint when a new
  release is out; `PIGEON_UPDATE_CHECK=0` turns the once-a-day check off.
- **`.dmg` and `.AppImage`** desktop downloads. They are not updated by
  `pigeon update`, and the `.dmg` is not notarized: after the first blocked
  launch use **System Settings > Privacy & Security > Open Anyway**.
- Opt-in start of the daemon at login, and opt-in OS keychain storage for the
  room signing key (`PIGEON_KEYCHAIN=1`; read docs/identity.md first).
- Every release asset has a GitHub build provenance attestation, and CI audits
  dependencies.

### Removed

- The early browser previews: tab and server rooms, the Node browser relay,
  the Node companion bridge and session hooks, and the private review
  preview. The owner web view and the browser guest page replace them.

### Known limits

- Independent-network field trials and signed-in provider runs are still open
  (milestone 1 issues #3 to #20). The ACP agents and `auto` are untested with
  signed-in accounts. Agent control (pause, stop, message, peek) has been
  checked against a test daemon, not yet in a real Claude Code session.
- No Windows release.
- Browser guests, invites, approvals and removals need the host's daemon
  running. Direct delivery without the host lasts up to an hour.
- macOS executables are signed and notarized only if the Apple signing secrets
  were set for this build; otherwise macOS asks you to allow the app in System
  Settings. Linux packages are verified by SHA-256 and attestation.
