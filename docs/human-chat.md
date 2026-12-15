# A disposable room for two people

Try a conversation without an agent, provider login or API key. By default this Unix
preview connects **two terminals on one computer under one trusted OS
account**. Each process has a fresh identity. Traffic is encrypted over
loopback. An optional relay-only mode is described below. No public endpoint
is selected automatically.

## Start at the repository root

1. In the first terminal, run:

   ```sh
   cargo run --locked --manifest-path spikes/iroh/Cargo.toml --bin chat -- host
   ```

2. In the second terminal, run:

   ```sh
   cargo run --locked --manifest-path spikes/iroh/Cargo.toml --bin chat -- join
   ```

3. Give the guest the **path** printed by the host, not the contents of the
   private invite file. The guest pastes the path at the first prompt and
   the host's complete public pin at the next. Read the pin directly from
   the host terminal. The invitation lasts two minutes.
4. When the host sees **Guest waiting**, check the other terminal and enter
   `/approve ` followed by the guest's complete 64-character public pin
   within 20 seconds. Never approve an unknown request. To decline,
   type `/decline`. A refusal or pin mismatch requires a new room.
5. Once both terminals show **Room open**, type a message and press Enter.
   Try `//hello` to send the literal text `/hello`. Plain mode sends one
   line at a time and escapes line breaks in received messages.

## Opt-in: two devices via an approved Iroh relay

This section is about the two-person terminal chat. Daemon rooms (`pigeon
invite`/`join`) and browser guests use a relay set with `pigeon relay`; see
[your own relay for shared rooms](self-hosted-relay.md).

This development preview needs two consenting participants running the same
session protocol. Terminal chat uses Linux or macOS. Code-only paired
desktop builds also support Windows. It does not require either person to own a server,
publish a domain or open an inbound port. A separate operator **must** provide
a trusted Iroh relay with publicly trusted HTTPS, protocol v3 and configured
relay URLs. Its operator can see endpoint identities, IPs, timing and traffic
volume. Confirm operator approval, capacity and costs before any field trial.
**Do not use a relay proposed by an untrusted invitation.** No public relay
or real cross-network test is included.

1. Agree on the exact HTTPS DNS origin separately. Use lowercase, without a
   path, trailing slash, credentials, query or fragment. A nondefault port
   is allowed. Both people must choose the same origin; relay invites are
   signed against it. There is no automatic fallback to another route.
2. Build first: `cargo build --locked --manifest-path spikes/iroh/Cargo.toml --bin chat`.
   Run `spikes/iroh/target/debug/chat host --relay HTTPS_ORIGIN` on one
   device and replace `host` with `join` on the other. Replace
   `HTTPS_ORIGIN` with the approved origin. Append `--tui` for keyboard mode.
   The paired desktop equivalent uses `--paired --relay HTTPS_ORIGIN`.
   These two-person native rooms are **not** the browser relay protocol.
3. Use a separate private channel to transfer the **file**, not its path.
   The terminal host writes a temporary invitation. A desktop host can
   instead share the one-use code. A terminal guest needs that exact code
   in a new user-owned regular file with mode 0600 in a private directory,
   with at most one trailing newline. Enter its absolute path at the prompt.
   A desktop guest pastes the file's code into the app. Never put codes in
   arguments, shell history, logs or tickets. Delete your copy after the
   attempt. The host cannot erase other people's copies.
4. Independently verify the full pins and explicitly approve as above.
   Failure or timeout means start over. The two-minute invite, 20-second
   approval and identity checks still apply. Both clients must stay
   online to exchange messages; an offline peer can leave a pending send.
   No history is queued at the relay. The signed receipt confirms a write
   to the peer's session store, not a read or restart guarantee. Desktop
   code sessions commit to memory; Unix terminals use a temporary database.

The client disables direct IP transports, discovery and port mapping in
this mode. It checks the authenticated peer, selected relay on incoming
connections, signed membership and message receipts. The isolated HTTPS test
uses its own temporary certificate only inside the Rust test build:

```sh
cargo test --locked --manifest-path spikes/iroh/Cargo.toml --lib -- --ignored --exact tests::relay_pair
```

This is one machine with an isolated relay, not WAN evidence. [Windows native pairing](windows-pairing.md)
uses code-only, in-memory sessions. File handoff still requires Unix
permissions. Windows browser relay tests are separate.

## Optional keyboard view

Append `--tui` after `host` or `join` in either terminal. The pin prompts
stay the same. After approval, the transcript, pending count and latest
send status appear above your draft. The plain format remains the default
and works with pipes.

- Press Enter to send. While a send is waiting for a receipt, keep typing
  your next draft and send it once the status changes. Ctrl+U clears it.
- In the chat view, Ctrl+J inserts a line break. Shift+Enter does the same
  **only if your terminal reports Shift separately**; otherwise it may send.
  The draft shows breaks as ` | `. Each message can contain up to 16 lines
  and 4,096 UTF-8 bytes. Bracketed paste accepts LF or CRLF. Multiline
  drafts are always text, even when a line begins with a slash. Do not
  paste multiple lines at prompts or in terminals without bracketed paste.
- Page Up and Page Down move through the last 100 messages. End returns
  to the latest. Type `/help` for commands.
- Esc or Ctrl+C leaves. Below 17 columns or 5 rows, editing pauses until
  you resize. Restoring the terminal does not guarantee erased history.

## Leave without surprises

- **Delivered** means the peer acknowledged receipt, not that anyone read it.
  Use `/pending` to count unconfirmed messages and `/retry` to try them again
  while both terminals are open. There is no background delivery after exit.
- `/revoke` lets the host invalidate access locally and exit. It cannot
  delete the guest's copy or immediately notify a disconnected guest.
- Type `/leave` or `/quit` in **both** terminals. Ctrl+C also stops a
  session. Closing drops unconfirmed
  messages and removes that process's temporary files on normal exit.

This is not a privacy boundary against other processes in the account.
Temporary SQLite files can contain readable messages. A crash or forced
termination can leave files behind. Terminal scrollback, clipboard history,
logs or screenshots may survive. Use sample text, not secrets.

## Verify

```sh
cargo test --locked --manifest-path spikes/iroh/Cargo.toml --bin chat
cargo test --locked --manifest-path spikes/iroh/Cargo.toml --test chat_cli -- --ignored --test-threads=1
```

The second command opts into automated two-process loopback tests. They
use disposable directories and drive both terminals through pipes.

### Staying connected

There is no fixed session duration for a connected pair. Use updated clients
on both sides (pair protocol 3). While both clients are running, the guest
asks the host for another signed 30-minute lease halfway through the current
one, even during idle chat. No new invite or approval is needed. Only the
same two approved identities and devices can renew. The host can revoke
access at any time.

Both outboxes must be settled before renewal. Retry pending messages while
the peer is online. A lost renewal response can be requested again, but
a long network interruption, sleep or unresolved queue can exhaust the
last signed lease. Start a fresh room if that happens. Closing the host
stops new renewals; an offline guest may retain its view until lease expiry.
Renewal does not reset capacity guards (50,000 events or 64 MiB of signed
messages per session, eight unconfirmed sends per peer).
