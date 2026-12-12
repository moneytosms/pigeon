# Optional native preview

The same local React fixture runs in a single Tauri 2 window. This is **not**
a network client or installer. No identity, durable storage, daemon IPC,
provider access or OS integration is connected here. Closing the window
discards the fixture. Use synthetic messages only.

## Build from the repository root

Use the repository Rust and pnpm versions and the
[Tauri 2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.
Linux needs GTK 3 and WebKitGTK 4.1 development packages, and a graphical
session to launch. macOS needs Xcode command line tools. This nested Cargo
workspace has its own lockfile so the main workspace can run without WebKit.

```sh
pnpm install --frozen-lockfile
pnpm --filter @pigeon/desktop run build
cd apps/desktop/src-tauri
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked
```

Build the frontend again after UI changes. Cargo embeds the contents of
`apps/desktop/dist`, so use a fresh production build, not a dev server.
The build script generates the small envelope icon locally. No Tauri CLI
or daemon is needed.

## Boundaries and checks

- Only the packaged entry document can navigate. Popups, downloads and
  webview permission requests are denied through Tauri's handlers. Keep
  WebKit and the OS patched; webview policy is not OS-level containment.
- The only declared [capability](https://v2.tauri.app/security/capabilities/)
  has no permissions. No app commands, remote origins or plugins are registered.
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
  Bundling is disabled. Windows is not a target for this preview.
