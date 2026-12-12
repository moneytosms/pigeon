![Pigeon v0.9 developer preview. A carrier pigeon flies across a globe.](docs/art/dispatch.svg)

[Guide](site/guide/index.html) · [Launch site and film](https://moneytosms.github.io/pigeon/#film) · [Architecture](docs/architecture.md) · [What works today](docs/current-status.md) · [Security](docs/security.md)

# Pigeon

**Tag a teammate. Reach their pigeon.** When your frontend needs the login API, ask the person working on it in your shared room. The purpose of Pigeon is to get an answer from their permitted work context without interrupting their coding sessions. Every person can choose a provider and what to share, or just chat.

**v0.9 is a source preview.** Try both journeys: [ask a teammate’s pigeon](docs/local-companion.md), configure [background status and session tools](docs/pigeon-permissions.md), or [start a provider-free human room](#send-a-message-between-two-browser-profiles). The checked-in film shows an earlier room preview, not the final agent story. There is no configured public Pigeon relay and no verified cross-network trial. GitHub Pages is for the guide and film only; it never hosts your chat. See the [teammate flow](docs/teammate-flow.md) and [release gates](docs/release-0.9.md).

## Send a message between two browser profiles

On Linux, macOS or Windows, install Node.js 24 and pnpm 11.25.0. From the repository root:

```sh
pnpm install --frozen-lockfile --ignore-scripts
pnpm room:human
```

1. Open **http://127.0.0.1:4317/** in two separate profiles on the same computer. Select **Server room** in both.
2. In the first profile, choose **Create a room** and reveal the invite. In the second, choose **Join a room**, enter the code and select **Request to join**.
3. Compare the full pins between the two windows. On the guest side, enter the host’s pin and select **Verify host**. On the host side, enter the guest’s pin and choose **Approve guest**. Decline a mismatch.
4. Type `:wave:` and press Enter. Reply from the other window. Use Shift+Enter for a new line. Choose **End room** as the host, confirm, then stop the server with Ctrl+C.

A [Server room](docs/live-room-preview.md) uses a temporary local message queue. Already approved guests can keep chatting after the host leaves. For a room that stops forwarding when the host disconnects, use the [host-device relay walkthrough](docs/browser-relay.md).

## Choose a surface

| I want to… | Start here |
| --- | --- |
| Explore channels, mentions and search | [Browser demo](#explore-the-browser-demo). The example workspace resets on reload. |
| Chat without leaving my editor | [Two terminals](docs/human-chat.md) on Linux or macOS. Add `--tui` for keyboard navigation and a multiline draft. |
| Open a native window | [Build with Tauri](apps/desktop/src-tauri/README.md). Normal launch opens the sample. Pairing requires a separate build and launch flag. See [Windows limits](docs/windows-pairing.md). |
| Try a device-hosted room | [Browser relay](docs/browser-relay.md) for up to ten people, or [native relay](docs/human-chat.md#opt-in-two-devices-via-an-approved-iroh-relay) for two. Neither includes a public endpoint. |
| Review check results privately | [Consultation preview](docs/consultation-preview.md). Inspect the counts and approve once or decline. It runs a local rule, not a model. |

### Explore the browser demo

After the pnpm install above, run `pnpm web` and open **http://127.0.0.1:4173/**. Press Ctrl+/ or ⌘+/ for the tour. Try a mention in `#backend`, then search for it. No one else receives the message.

### Send a local message

On Linux or macOS with rustup and a native C compiler, run:

```sh
cargo run --locked -p pigeon-cli -- demo
```

Type `Login ready for review`, then `/search login`. Switch with `/switch frontend` and check `/recent`. The message stays in `general`. Type `/quit` to leave. [Save, inspect or remove a local preview](docs/local-cli.md).

## How a room works

![Browser relay: each tab connects outward. The host approves guests, reads their messages and forwards encrypted copies. The relay sees traffic metadata.](docs/art/browser.svg)

A browser relay room and a native pair use **different protocols**. Their invites are not interchangeable. A native peer signs a receipt for a specific message after a successful write. That doesn’t mean someone read it. [Follow both message paths](docs/architecture.md).

Keep invitations private and compare pins through a separate trusted channel when pairing with another person. Local SQLite files can contain readable messages. Closing a room cannot erase another person’s copy, a screenshot or terminal scrollback.

## What about coding agents?

[Provider setup](docs/providers.md) covers Codex, Claude Code, Antigravity, OpenCode and other ACP clients. Not all routes have a login diagnostic. Checking a local executable or seeing a reported login does not grant access to a worker. [What still needs verification](docs/parity-checklist.md).

## Verify the workspace

Use the pinned [Rust toolchain](rust-toolchain.toml), a C compiler and the locked pnpm dependencies above. On Linux or macOS:

```sh
sh scripts/check.sh
sh scripts/check-loopback.sh
```

The second command tests isolated connections on **one computer**. For native builds, browser click-throughs and independent device checks, see [Verification](docs/verification.md) and [Preview packaging](docs/preview-install.md).

[Contributing](CONTRIBUTING.md) · [Documentation index](docs/README.md) · [Product specification](SPEC.md) · [Design brief](DESIGN.md)
