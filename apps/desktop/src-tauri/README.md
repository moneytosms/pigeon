# Optional native preview

By default, a single Tauri 2 window runs the disposable React fixture.
On Linux and macOS you can also open **one read-only snapshot** of a local CLI channel. This is
not live chat, an authenticated IPC service, or an installer. Neither mode
gives the webview a path, filesystem access, native commands, or a provider.
Use synthetic messages only.

## Build from the repository root

Use the repository Rust and pnpm versions and the
[Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.
Linux needs GTK 3 and WebKitGTK 4.1 development packages, and a graphical
session to launch. macOS needs Xcode command line tools. On Windows,
use the MSVC Rust toolchain, Visual Studio C++ Build Tools with a Windows
SDK, and the WebView2 Runtime. This nested Cargo
workspace has its own lockfile so the main workspace can run without WebKit.

```sh
pnpm install --frozen-lockfile --ignore-scripts
pnpm --filter @pigeon/desktop run build
cd apps/desktop/src-tauri
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked
```

The no-argument sample uses the platform webview: WebKitGTK on Linux,
WKWebView on macOS and WebView2 on Windows. The default Windows build refuses
`--paired`, `--snapshot` and `--check-snapshot` before a window opens.
The [Windows paired build](../../../docs/windows-pairing.md) supports
code-only sessions, not file storage or snapshots. Build from source; these instructions do not install a signed
application. For browser-only setup see [the demo](../../../README.md).

WebView2 loads packaged assets through Tauri’s
[virtual HTTPS origin](https://docs.rs/tauri/2.13.0/tauri/webview/struct.WebviewWindowBuilder.html#method.use_https_scheme)
`https://tauri.localhost/`. Linux and macOS use `tauri://localhost/`.
Neither starts an HTTP server. Only the current platform’s root or
`index.html` may navigate. The Windows build generates its ICO resource in
Cargo’s output directory from the same PNG used on Unix.

Build the frontend again after UI changes. Cargo embeds the contents of
`apps/desktop/dist`, so use a fresh production build, not a dev server.
The native preview embeds the static 256 px PNG exported from the same
[carrier artwork](../public/pigeon.svg) as the browser. To regenerate after
an artwork change, run `CHROMIUM=/path/to/chromium node scripts/render-icon.mjs`
at the repository root. The export uses reduced motion and an offline page.
Normal builds do not require Chromium, the Tauri CLI or a daemon.

## Open one channel from a local preview

Build both executables first. From the repository root, with default Cargo
target directories:

```sh
cargo build --locked -p pigeon-cli
cargo build --locked --manifest-path apps/desktop/src-tauri/Cargo.toml
target/debug/pigeon local "$HOME/.pigeon-preview"
```

Copy the room ID, send a synthetic message in `general`, and enter `/quit`.
Replace `ROOM_ID` with its 32 hex digits:

```sh
target/debug/pigeon snapshot "$HOME/.pigeon-preview" ROOM_ID general |
  apps/desktop/src-tauri/target/debug/pigeon-desktop-preview --snapshot
```

Use `--check-snapshot` instead for a headless validation (zero exit code
on success, no data printed). The viewer reads one pipe within ten seconds.
Cmd/Ctrl+F filters the displayed messages, not the database. Clear the search
with Escape. Launch again to see new rows. The viewer closes on expiry.

This path requires a newly created, explicitly marked preview room. Existing
unmarked rooms and roster-backed rooms are excluded. The CLI may perform
normal database migrations and expiry maintenance. The only fields sent are
format version, selected channel name, expiry and the latest whole message
bodies (at most 50 messages and 256 KiB of text). No IDs, paths, signatures
or keys enter the viewer. Plaintext pipe input is not authenticated and is
never proof of authorship. Pipe directly between trusted local binaries;
a pipe does not authenticate its reader or writer. Do not redirect through
a log, saved file, or another process. Closing is not secure erasure.

## Opt in to live local pairing

This is a separate experiment for **two native windows on one computer,
under one trusted OS account**. Neither regular launch nor `--snapshot`
enables it. In loopback mode it does not pair with CLI invitations, sync the sample timeline,
or call an agent.

Build the frontend as above, then run from the repository root:

```sh
cargo build --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --features paired
apps/desktop/src-tauri/target/debug/pigeon-desktop-preview --paired
```

Run the second line again in another terminal. In one window create a room
and reveal its single-use private code. In the other choose **Join a room**,
paste that code, and compare the full host pin directly with the first
window. Check the full guest pin from the second window before approving
in the first. Never approve an unexpected request. The invite lasts two
minutes; the host has at most 20 seconds to review. Keep the code out of
logs, recordings and clipboard history. If leaked, close and restart.

- The local Iroh transport binds to loopback. It uses temporary identities
  and one in-memory SQLite database per participant. Receipts confirm
  session commits, not durable history. Swap, dumps and clipboard history
  can outlast the room. Closing does not delete the peer's copy. Use fictional data.
- The view shows the latest 40 messages. Press Enter to send or Shift+Enter
  for a new line. Each message can contain up to 16 lines and 4,096 UTF-8
  bytes. Only LF line breaks are accepted by the native bridge. Retry pending
  delivery before sending another. Delivery confirms receipt, not reading.
  Leave discards pending work and requests cancellation; a send may
  already have arrived.
- Both the **paired** Cargo feature and **--paired** runtime switch are
  required. Only that local webview receives one typed command, `paired`.
  It accepts fixed room actions, no paths, URLs, shell commands or provider
  settings. This is not an authenticated general daemon connection.

Desktop composer: **Enter** sends, **Shift+Enter** starts a new line. Type
`:wave:` for 👋 or choose a local emoji suggestion. Ordinary colons and pasted
text stay literal. Emoji glyphs use your system fonts.

Test the actor and compiled permissions without launching a graphical session:

```sh
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --features paired
```

## Pair devices through a native relay

The Linux, macOS and Windows paired builds can also open an **explicit two-device
Iroh relay** session. Start the paired binary on each device with the same
approved Iroh HTTPS origin. The following address is a placeholder, not a
public relay or an endpoint operated by Pigeon:

```sh
apps/desktop/src-tauri/target/debug/pigeon-desktop-preview --paired --relay https://relay.example
```

No relay is selected automatically. The route is fixed before the window
opens. The renderer only sees a mode flag and cannot choose a URL. Do not put
credentials in the origin. Neither participant needs a personal domain,
public server, or inbound port forwarding. This protocol is **not**
the [browser relay](../../../docs/browser-relay.md); invites do not cross
between them.

Choose **Create a room** on the host, then **Reveal invite**. Send the
one-use native code privately and exchange full pins through an independent
trusted channel. The other person chooses **Join a room**, pastes the code
and host pin, and sends the guest pin back for the host to verify within 20
seconds. Decline unfamiliar requests. Use synthetic data: the same temporary
storage and cleanup limitations as local pairing apply. The operator sees
network metadata. No cross-network field trial has yet been verified.

## Boundaries and checks

- Only the packaged entry document can navigate. Popups, downloads and
  webview permission requests are denied through Tauri's handlers. Keep
  WebKit and the OS patched; webview policy is not OS-level containment.
- The only declared [capability](https://v2.tauri.app/security/capabilities/)
  has no permissions. Demo and snapshot modes register no app commands.
  The runtime grant above is for the paired webview only. No remote origins
  or plugins are granted.
  The [CSP](https://v2.tauri.app/security/csp/) blocks network fetches, frames
  and external assets. Inline **style attributes** position virtual message
  rows; scripts still require packaged sources.
- Before shipping, smoke-test on both Linux and macOS: launch offline,
  resize to 680×480, switch channels, send a synthetic message, close and
  reopen to verify it is gone. Confirm no remote navigation or popup opens.
  Verify accessibility and WebKit rendering on each target. Do not disable
  the webview sandbox to make a headless test pass.
- Release requires authenticated local IPC and reviewed typed permissions,
  OS key storage, platform security review, signing and packaging checks.
  Bundling is disabled. Test the sample on WebView2 separately before release.

### Optional browser smoke test

After building both the CLI and frontend, set `CHROMIUM` and `NODE_PATH`
as in the repository README. From the root on Linux or macOS:

```sh
dir=$(mktemp -d)
room=$(printf 'A 🕊\n<img src=https://example.invalid/>\n%s\n/switch backend\nsecret\n/quit\n' \
  "$(printf '%03000d' 0 | tr 0 z)" | target/debug/pigeon local "$dir/db" | sed -n '1s/^Room //p')
target/debug/pigeon snapshot "$dir/db" "$room" general |
  node apps/desktop/tests/snapshot-smoke.cjs
```

This uses synthetic data in a private temporary directory. It checks the
production frontend at 1320, 680 and 340 pixels against an in-memory
fixture origin, not Tauri itself. Remove the temporary test directory after
use. The native window still needs platform checks with the sandbox intact.

### Linux native integration check

With the prerequisites in [the Linux job](../../../.github/workflows/native-preview.yml)
and the locked pnpm dependencies installed, run `sh scripts/check-native.sh`
at the root. Use `--headless` to stop after compilation, tests, and the
actual CLI-to-native validation pipe without launching any window.

The full check uses a new Xvfb display and D-Bus session, a temporary home
and synthetic room. It checks the viewer's window pixels with local OCR,
then filters with Ctrl+F and clears with Escape. It does not save or upload
screenshots. A missing display, broken webview sandbox or unreadable test
text fails this check; do not disable the sandbox to force a pass.

The separate paired CI check uses another isolated Xvfb display and its
temporary clipboard to exercise two native `--paired` windows with
synthetic messages. Neither Linux check verifies macOS, communication
between separate computers, or a general-purpose daemon connection.
