![Pigeon. A carrier pigeon flies across a globe.](docs/art/dispatch.svg)

# Pigeon

**Tag a teammate. Reach their pigeon.** Open a room to talk to your team. When you have a question about someone else's project, select them in the mention picker. Their Pigeon can draft an answer from the project they chose. They review it before it goes to the room. They don't need to hand over their coding session or API key.

## Try the milestone 1 candidate

Desktop, terminal and the optional local browser view use **one daemon**. Use a Linux or macOS build from [the milestone PR](https://github.com/moneytosms/pigeon/pull/21). These are unsigned test builds, not a release. From the extracted Actions artifact:

```sh
python3 install.py desktop --from-dir . --launch
# Or, without a graphical app:
python3 install.py lean --from-dir . --launch
```

- **Desktop:** Choose a name, create a room, and share the invite privately. Your teammate requests to join; you review their name and short member ID before admitting them.
- **Terminal:** Run `pigeon tui`. F9 creates a room, F3 joins by link, and F5 selects a teammate to ask. Use `pigeon --help` for scripting or [the terminal guide](docs/lean.md) for more shortcuts.
- **Owner browser:** With the desktop package installed, run `pigeon web` for the same UI on loopback. Ctrl+C revokes that window's access. Never share its local URL as a room invite.
- **Browser guest:** A guest invite uses the same native room protocol, requires host approval, and cannot host a provider. The static guest and relay path is still a field-test gate; use the desktop or terminal candidate for normal testing.

The **Local** room isn't shared. Your name, rooms, and chat history survive a restart. Keep the host online for message delivery and admit only people you expect. Local SQLite history is readable by the account that owns it; removing a member cannot erase existing copies.

## Ask a teammate or look at your own sessions

In a shared room, open **Your pigeon** to pick your provider and local project. Select a teammate in the composer to ask them. Pasted or quoted mentions alone do not run providers. Drafts stay in the recipient's private **Requests** view until published. **Your agents** lists session metadata separately from rooms. Pigeon does not resume a coding session or show its transcript to teammates.

Claude Code, Codex, OpenCode and Antigravity adapters are included as approval-only previews. Supported versions, sign-in and features vary; read [the adapter limits](crates/daemon/src/provider/adapter-limits.md). Automatic replies require a separately contained provider. The automated trust tests use a fixture; none of these four adapters qualifies for unattended sends.

## Develop and verify

Use the pinned Rust toolchain and Node.js 24 with pnpm 11.25.0.

```sh
pnpm install --frozen-lockfile --ignore-scripts
sh scripts/check.sh
cargo run --locked -p pigeon-cli -- tui
```

See [source builds and installation](docs/lean.md), [the local API](docs/daemon-api.md), [milestone scope](docs/milestone-1.md), and [the two-network field test](docs/milestone-1-field-test.md). Prior preview modes remain for comparison until their replacements pass field checks. The launch film shows an earlier preview.
