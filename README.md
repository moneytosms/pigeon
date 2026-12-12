<img src="apps/desktop/public/pigeon.svg" width="88" height="88" alt="Pigeon, an envelope-carrying bird">

# Pigeon

Temporary rooms for teams working with coding agents.

A teammate asks, *“Can I integrate the login endpoint yet?”* The goal is for your pigeon to answer with what it can verify, when it checked, and what's still unknown, without interrupting your coding session.

**Local development preview.** You can try the signed message path in a terminal or explore a separate browser demo. Neither connects to peers or consults a coding agent. An opt-in human-only terminal room connects two local processes over encrypted loopback. There is no live service. No login or API key is needed. Use fictional data: SQLite storage is **not encrypted**.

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

## Try a disposable room

[The human-only terminal preview](docs/human-chat.md) connects two terminals on the same Unix computer. It requires an independently checked invitation and owner approval, with no account or provider setup. Add `--tui` to both commands for the focused, keyboard-driven view. Plain mode is still the default. No internet peers or public server are enabled.

## Try the experimental desktop pair

[Build the opt-in Tauri pairing mode](apps/desktop/src-tauri/README.md#opt-in-to-live-local-pairing). It can create or join one human-only room from two windows on the same computer. It is separate from the browser demo and has no public listener, background agents or provider setup. Verify the full pins before approving a join.

For two-device previews, see the [native Iroh relay guide](docs/human-chat.md#opt-in-two-devices-via-an-approved-iroh-relay)
and [installer checks](docs/preview-install.md). Windows packaging does not
enable native chat. No shared relay is configured by default.

## Try a live browser room

[Try a device-hosted relay room](docs/browser-relay.md). The creator's tab approves guests and must stay online. Everyone connects outward to a separate relay. No personal server, domain or port forwarding is needed. The included test runs locally; there is no public relay configured.

Run `pnpm room:live` for the [local browser-hosted and server-hosted previews](docs/live-room-preview.md). Both require a private one-time invite and independent pin checks. The existing browser demo still has no live room capability.

## Explore the browser demo

Use Node.js 24 and pnpm 11.25.0:

```sh
pnpm install --frozen-lockfile --ignore-scripts
pnpm web
```

Open [127.0.0.1:4173](http://127.0.0.1:4173/). This builds the browser demo and serves it on your computer only. Stop it with Ctrl+C. No Docker, Rust, provider or native app is needed. For source edits, use `pnpm dev` instead.

**Static files:** `pnpm build:web` produces `apps/desktop/dist-web/`. Serve the contents with an HTTP static file server at `/` or a directory URL such as `/pigeon/` (include the final slash). Do not open `index.html` as a local file. This build omits native pairing and snapshot entry points. It does not deploy anything or start a chat service.

Choose **Demo guide** (**Guide** on small screens) or press Ctrl+/ or ⌘+/ for a four-step tour. Try a message in BeachHack’s `#backend`, mention a sample member, then search for it. Reload to reset. The demo never notifies anyone or runs an agent.

**Which preview should I use?**

- To explore the interface, stay in the browser. The rooms and messages are examples, not your CLI database.
- To exchange messages, [pair two terminals on one computer](docs/human-chat.md). The browser does not join that room.
- To inspect a [read-only snapshot in the native window](apps/desktop/src-tauri/README.md#open-one-channel-from-a-local-preview), pipe a local CLI channel into Tauri. Without a snapshot the window opens the same demo as the browser.

## Review a private consultation

Try the [desktop or terminal review](docs/consultation-preview.md) with known
check totals. It uses a local rule and never contacts a provider. The
[optional Codex login check](docs/providers.md#check-a-local-codex-login-optional)
does not grant agent execution.

## What's wired up?

[Current status](docs/current-status.md) maps the desktop, snapshot and terminal entry points to the specification's milestones.

- **CLI:** signs and verifies messages locally before storing them. There is no active peer listener or relay.
- **Admission:** approval commits a signed roster and a spent-invite marker together. Current membership and revocation survive reopening SQLite. Outstanding invitations intentionally die with the owner process. [Membership details](docs/membership.md).
- **Transport:** a [separate Iroh 1.7.0 experiment](spikes/iroh/README.md) passed direct and forced HTTPS relay checks on one Linux machine. Both paths used loopback. There is also a [manual private-LAN trial](spikes/iroh/README.md#optional-unverified-field-exercise-two-hosts-on-one-isolated-lan), not yet run on separate machines. The WAN and relay fallback across networks remain unverified.
- **Providers:** no coding harness is connected. [Provider setup](docs/provider-reuse.md) explains which T3 Code and Orca patterns fit Pigeon. [Provider readiness](docs/providers.md) and [OS key storage](docs/identity.md) list the checks required before activation.

## Verify the workspace

After installing both toolchains and the locked UI dependencies, run `sh scripts/check.sh` for formatting, Clippy, Rust and frontend tests, type-checking and the browser build. The transport experiment runs separately. See [Contributing](CONTRIBUTING.md).

Read the [transport options](docs/transport-options.md) for the Iroh decision and when a different encrypted stack makes sense. See the [local stress report](docs/local-stress.md) and [encrypted terminal benchmark](docs/terminal-stress.md) for workload details and measured latency.

[Verification guide](docs/verification.md): reproduce crash recovery, run the isolated transport suite and distinguish local checks from trials on independent machines.

### Optional checks

- [Security boundaries and open risks](docs/security.md) describe what these tests do and do not establish.
- [Two-process delivery test](spikes/iroh/README.md#opt-in-two-processes-one-machine): separate owner and guest processes prove admission, lost-receipt recovery, deduplication, and revocation over authenticated loopback QUIC. [Signed receipts](docs/receipts.md) are bound to one peer and one signed frame. This does not establish separate-network delivery.
- [Native source preview](apps/desktop/src-tauri/README.md): follow the separate build and test instructions for Tauri. The native window opens the disposable UI by default. You can also pipe one expiring, read-only snapshot from a new local preview room into it. The viewer gets no database path, signing keys or IPC permissions. A graphical session is needed to test it. The source checks do not certify runtime behavior on Linux or macOS, and there is no installer.

To run the browser smoke locally with an installed Chrome or Chromium binary, use the locked Playwright driver. The scripts start temporary loopback previews on ports 4203 (desktop) and 4221 (static web) and shut them down after each test.

```sh
pnpm build
CHROMIUM=/absolute/path/to/chromium node apps/desktop/tests/preview.mjs
pnpm build:web
CHROMIUM=/absolute/path/to/chromium node apps/desktop/tests/web.mjs
```

## What counts as ready?

These are acceptance criteria, **not** a list of shipped features.

| Stage | Evidence required |
| --- | --- |
| M0 · Feasibility | Check provider restrictions without disturbing a live worker. Test direct and forced-relay connections across networks. Record failures on macOS and Linux. |
| M1 · Human chat | Three independent machines join with owner approval, exchange authenticated messages, reconnect and recover offline messages. Test expiry, revocation, search and room deletion. |
| M2 · Desktop | Exercise setup, channels, mentions, notifications and local controls with keyboard navigation and at narrow widths. |
| M3 · Read-only replies | Verify a supported CLI can consult only approved sources. Show freshness and let chat continue if login fails. |
| M4 · Consultation | Test approval, cancellation and limits. Prove the active worker remains unchanged. |
| M5 · Distribution | Validate recovery, upgrades, signed installers and a three-person trial. Review abuse cases before release. |

The [specification](SPEC.md) defines intended behavior. The [design guide](DESIGN.md) describes the experience.
