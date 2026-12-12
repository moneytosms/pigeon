# A disposable room for two people

Try a conversation without an agent, provider login or API key. This Unix
preview connects **two terminals on one computer under one trusted OS
account**. Each process has a fresh identity. Traffic is encrypted over
loopback. There is no public relay, LAN discovery or cross-device chat.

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
  session. The room lasts at most 30 minutes. Closing drops unconfirmed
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
