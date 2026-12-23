![Pigeon. A carrier pigeon flies across a globe. Your agents, your board, and your team’s pigeons.](docs/art/dispatch.svg)

# Pigeon

**Your agents, your board, and your team's pigeons.** Pigeon runs on your
computer. It shows which of your coding agents needs you, keeps a board
and usage view current, and lets you ask a teammate's Pigeon when your work
depends on theirs.

- **On your own:** `pigeon watch`, `pigeon board` and `pigeon usage` work with
  no room at all, and nothing in them leaves your computer.
- **With your team:** tag a teammate in a private room. Their Pigeon can draft
  an answer from projects they choose. They can edit, approve or decline it
  without handing over a session, transcript or API key.
- **Your rules:** every room starts approval-only. Letting your Pigeon draft or
  answer on its own is opt-in per room, inside rules you write and fixed checks
  it can't skip.

How the pieces fit: [docs/architecture.md](docs/architecture.md).

[Launch film and field guide](https://moneytosms.github.io/pigeon/) ·
[Milestone 1 candidate](https://github.com/moneytosms/pigeon/pull/21)

## Use Pigeon from a coding agent

Copy [skills/pigeon](skills/pigeon/SKILL.md) into your agent’s skills directory
(for example, `~/.agents/skills/pigeon/SKILL.md` or `~/.claude/skills/pigeon/SKILL.md`).
With `pigeon` on PATH, try “Use Pigeon to summarize the last 12 messages in
the Design room. Draft a follow-up for me to review.”

## Try the candidate

From a [published release](https://github.com/moneytosms/pigeon/releases), on Linux or
macOS with Python 3.9 or newer:

```sh
curl -fsSL https://github.com/moneytosms/pigeon/releases/latest/download/install.sh | sh
# without the desktop app: ... | sh -s -- lean
```

Releases also carry a `.dmg` (macOS) and `.AppImage` (Linux). The `.dmg` is not
notarized, and neither is updated by `pigeon update`.

Later, `pigeon update` moves you to the newest release (Pigeon shows a quiet
hint when one is out). Before the
first release is published, use a CI candidate instead:

Use an unsigned Linux or Apple silicon macOS candidate from the
[package workflow](https://github.com/moneytosms/pigeon/actions/workflows/release-candidate.yml).
Choose a successful run for your revision, extract the outer artifact and review
the SHA-256 manifest. From that folder, run one command as your normal user
with Python 3.9 or newer:

```sh
python3 install.py desktop --from-dir . --launch
# Or, without the graphical app:
python3 install.py lean --from-dir . --launch
```

- **Desktop:** Choose a display name, create a room and copy the invite. The other
  person pastes it under **Join a room**. Confirm their identity before approving.
  Alt+B toggles the sidebar. Ctrl+backtick opens your preferred terminal.
  Choose an external app or the embedded shell in **Settings > Workspace**.
  The bottom bar links to Requests and Usage.
- **Terminal:** Run `pigeon tui`. F9 makes an invite, F3 joins and F5 selects a
  teammate. The [terminal guide](docs/lean.md) covers commands and uninstall.
- **Owner web:** With Desktop installed, run `pigeon web`. Keep its URL private.
  Ctrl+C revokes the browser window’s access.
- **Browser guest:** The HTTPS invite can open the matching guest page when deployed.
  Guests need host approval and do not run providers.
- **Windows:** The separate artifact is a desktop preview, not the shared-daemon
  candidate. Use Linux or macOS for the teammate workflow.

The **Local** room is not shared. Keep the host daemon online to admit people and for browser
guests. If it goes offline, members [keep talking directly](docs/host-offline.md) for up to an hour.
Removing someone stops future access; it cannot erase copies they already received.

## Ask a teammate’s Pigeon

1. On the recipient’s machine, use a disposable project with a non-sensitive fact.
   Sign in through the provider’s own app. In **Your pigeon**, choose a provider,
   create a named project with one or more folders and select **Save for this room**.
   Rooms can reuse projects. Pigeon searches up to eight assigned folders per room
   and labels evidence by project and folder.
2. Choose a person or their Pigeon in the mention picker. Mentioning a person
   notifies them and lets their Pigeon draft under the room’s rules. Pasted or
   quoted mention text alone does not route an ask.
3. The recipient opens **Requests**, selects **Prepare draft**, then edits and
   approves the result or declines. Only the approved answer appears in the room.
4. **Agents > Ask** is for private project and session questions. Pigeon does not
   take over a running coding session or publish its transcript.

Claude Code, Codex, OpenCode and Antigravity work, plus more agents over
[ACP](docs/acp-agents.md). Every provider starts approval-only. At the `draft`
level your pigeon drafts on its own and you send; it sends on its own only at
`auto`, within your rules and with a provider you cleared
(`pigeon autonomy provider ID on`). See the [adapter limits](crates/daemon/src/provider/adapter-limits.md).

**Do not disturb** mutes notifications and holds requests. **Auto** status
mutes notifications while keeping existing reply rules active. Choosing that
status alone never grants permission to publish.

## Private to you

- **Agent watch:** `pigeon watch` (or the **Agents** page) shows which coding agents on
  this computer need you. Hooks send events and ids, never prompts. [Setup](docs/watch.md).
- **Board and usage:** `pigeon board` tracks milestones, lists and lanes with an
  estimated finish range. `pigeon usage on` reads local Claude Code, Codex,
  Antigravity and OpenCode records. Costs are API list-price estimates.
  The status bar checks signed-in providers on demand. Claude limits require
  Orca’s local readings. Antigravity uses its own CLI to check account limits.
  [Commands](docs/lean.md).
- **Rules:** `pigeon autonomy --room ROOM ask|draft|auto` sets how far your pigeon
  goes in a room. [Permissions](docs/pigeon-permissions.md).

## What’s verified

See the [acceptance ledger](docs/milestone-1-status.md) for exact CI evidence and
the [field checklist](docs/milestone-1-field-test.md) for the independent-network
trial. The launch film depicts the workflow with staged data; it is not a record
of a signed-in provider run.

## Build from source

Use rustup (it installs the pinned toolchain on first use), Node.js 24,
pnpm 11.25.0, Python 3 and a C compiler (SQLite builds from source). From the
repository root:

```sh
pnpm install --frozen-lockfile --ignore-scripts
sh scripts/check.sh
```

Then run one surface. They share the same daemon, name and rooms:

```sh
# Terminal chat
cargo run --locked -p pigeon-cli -- tui
# Your daemon in a local browser window (needs a default browser)
pnpm web
```

The desktop window needs the Tauri system libraries; see
[run from source](apps/desktop/src-tauri/README.md#run-from-source).
`cargo run --locked -p pigeon-cli -- --help` lists the scriptable commands.

[Daemon API](docs/daemon-api.md) · [Milestone scope](docs/milestone-1.md) ·
[Release gates](docs/release-0.9.md) · [Film source](launch-film/)
