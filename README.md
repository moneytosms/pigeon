# Pigeon

Temporary rooms for teams working with coding agents.

A teammate asks, *“Can I integrate the login endpoint yet?”* The goal is for your pigeon to answer with what it can verify, when it checked, and what's still unknown, without interrupting your coding session.

**Local development preview.** You can try the signed message path in a terminal or explore a separate browser demo. Neither connects to peers or consults a coding agent. The separate transport fixture tests two local processes, not a live service. No login or API key is needed. Use fictional data: SQLite storage is **not encrypted**.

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

## Explore the browser demo

Use Node.js 24 and pnpm 11.25.0:

```sh
pnpm install --frozen-lockfile --ignore-scripts
pnpm dev
```

Open the loopback URL printed by Vite. Stop it with Ctrl+C. Don't expose this server on the network. The browser uses demo data, not the CLI database or a native bridge.

## What's wired up?

- **CLI:** signs and verifies messages locally before storing them. There is no active peer listener or relay.
- **Admission:** approval commits a signed roster and a spent-invite marker together. Current membership and revocation survive reopening SQLite. Outstanding invitations intentionally die with the owner process. [Membership details](docs/membership.md).
- **Transport:** a [separate Iroh 1.7.0 experiment](spikes/iroh/README.md) passed direct and forced HTTPS relay checks on one Linux machine. Both paths used loopback. This does not demonstrate connectivity between different networks.

## Verify the workspace

After installing both toolchains and the locked UI dependencies, run `sh scripts/check.sh` for formatting, Clippy, Rust and frontend tests, type-checking and the browser build. The transport experiment runs separately. See [Contributing](CONTRIBUTING.md).

### Optional checks

- [Security boundaries and open risks](docs/security.md) describe what these tests do and do not establish.
- [Two-process delivery test](spikes/iroh/README.md#opt-in-two-processes-one-machine): separate owner and guest processes prove admission, lost-receipt recovery, deduplication, and revocation over authenticated loopback QUIC. [Signed receipts](docs/receipts.md) are bound to one peer and one signed frame. This does not establish separate-network delivery.
- [Native source preview](apps/desktop/src-tauri/README.md): follow the separate build and test instructions for Tauri. The native window opens the disposable UI by default. You can also pipe one expiring, read-only snapshot from a new local preview room into it. The viewer gets no database path, signing keys or IPC permissions. A graphical session is needed to test it. The source checks do not certify runtime behavior on Linux or macOS, and there is no installer.

To run the optional browser smoke test, use an external installation of `playwright-core` and a compatible Chromium executable. No change to the workspace dependencies is needed. In one terminal:

```sh
pnpm build
pnpm --filter @pigeon/desktop run preview --port 4203 --strictPort
```

In another terminal at the repository root, substitute the paths on your machine:

```sh
NODE_PATH=/path/to/external/node_modules CHROMIUM=/path/to/chromium node apps/desktop/tests/smoke.cjs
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
