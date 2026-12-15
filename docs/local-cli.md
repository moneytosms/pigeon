# Local message history

The main CLI is for one person. It does not connect to a peer. For a live conversation, follow the [two-terminal guide](human-chat.md) instead. Use fictional data: local messages are readable on disk.

## Send a local message

On Linux or macOS, install rustup and a native C compiler. The repository pins Rust in `rust-toolchain.toml`. From the repository root:

```sh
cargo run --locked -p pigeon-cli -- demo
```

Type the following lines in Pigeon:

```text
Login endpoint ready for review.
/search login
/switch frontend
Waiting on the integration test.
/switch general
/recent
/quit
```

Switching back to `general` shows the first message, not the frontend update. Other channels are `backend` and `integration`. Use `//` to start a message with a literal slash.

The demo removes its temporary directory on normal exit. To inspect history after quitting, start a **new** session with a private directory under a trusted parent:

```sh
cargo run --locked -p pigeon-cli -- local "$HOME/.pigeon-preview"
```

Copy the room ID printed at startup, send a message in `general`, then enter `/quit`. Replace `ROOM_ID` below with the 32-character ID:

```sh
cargo run --locked -p pigeon-cli -- history "$HOME/.pigeon-preview" ROOM_ID general
```

Each session creates a fresh signing identity and a one-hour room. History shows up to 50 recent messages for an unexpired room, not a way to resume that identity. Expiry maintenance runs on access; it does not guarantee secure erasure. Local database contents are not proof of authorship.

### Remove one local preview early

After quitting, replace **both** placeholders with the same lowercase room ID printed at startup. This is optional and cannot be undone.

```sh
cargo run --locked -p pigeon-cli -- forget-local "$HOME/.pigeon-preview" ROOM_ID --confirm ROOM_ID
```

This removes that preview's channels, messages, search entries and pending deliveries in one transaction. It refuses unmarked older rooms and peer rooms. It never sends a wipe request. Already open snapshots, terminal scrollback, backups and disk remnants can outlive deletion. Private file permissions do not protect against another process running as your OS user.

## Pause or clear the pigeon for one room

These commands talk to your daemon about a shared room, not a local preview. Replace `ROOM_ID` with the room's 32-character ID.

```sh
pigeon pause --room ROOM_ID on    # stop drafting and publishing in this room
pigeon pause --room ROOM_ID off   # resume; other rooms were never affected
pigeon pause on                   # pause automatic replies in every room
pigeon settings --room ROOM_ID    # shows both "paused" (global) and "room_paused"
pigeon clear --room ROOM_ID       # forget this room's binding, trust, requests and sent log
```

A paused room keeps its queued requests until they expire, but nothing runs or publishes there, including replies you approve. Global pause still wins over a resumed room. `clear` also cancels running work for the room and cannot be undone; it does not lift a room pause, and it never sends anything to the room. Bind the room again to use the pigeon there.
