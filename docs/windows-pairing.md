# Windows native pairing

Build the [native preview](../apps/desktop/src-tauri/README.md) with the
MSVC Rust toolchain, Windows SDK, Visual Studio C++ Build Tools and WebView2.
The default build is a sample. The paired build also starts in sample mode
unless you pass `--paired`. For the first test, use two local windows on
one trusted account and fictional text.

```powershell
pnpm install --frozen-lockfile --ignore-scripts
pnpm build
$manifest = 'apps/desktop/src-tauri/Cargo.toml'
cargo build --locked --manifest-path $manifest --features paired
$desktop = '.\apps\desktop\src-tauri\target\debug\pigeon-desktop-preview.exe'
Start-Process $desktop -ArgumentList '--paired'
Start-Process $desktop -ArgumentList '--paired'
```

Create a room in one window. Reveal the one-use code and enter it in the
other window with the complete host pin. Compare the guest pin independently
before approving. Clear clipboard history after the test. For separate
devices use the [explicit native relay route](human-chat.md#opt-in-two-devices-via-an-approved-iroh-relay)
on both ends. There is no default relay, browser bridge or automatic
discovery. Both ends need the same session protocol version.

## Why there is no Windows room file

The code-only path keeps a single unnamed SQLite database per participant,
shared only by that participant's send and receive tasks. Pigeon checks for
an empty database filename, in-memory journal and in-memory temp storage;
an error stops admission. Closing the room discards the database when both
tasks release it. **Delivered** means the peer signed a session commit,
not that the message survives a crash or was read. A different session
protocol prevents an older peer from mistaking this for its file-backed
contract. OS swap, dumps, clipboard history and screenshots can still retain
content. This does not protect against other processes in the same account.

The file-backed [store](../crates/store/src/lib.rs) still refuses Windows
before creating files. There is no fallback to a default temporary folder.
Unix invite files, native snapshots and the file-based terminal chat are
not Windows features. Persistent Windows support still needs reviewed ACL
creation, ownership and reparse-point checks, and verification of **every**
database, journal and sidecar. See [Windows file security](https://learn.microsoft.com/en-us/windows/win32/fileio/file-security-and-access-rights)
and [SQLite memory databases](https://www.sqlite.org/inmemorydb.html).

## Verification

The [Windows CI steps](../.github/workflows/native-preview.yml) build both
profiles, verify forbidden arguments, check that disk storage is refused,
run the paired actors and one-machine TLS relay, and install and remove both
binaries in a temporary user directory. To repeat the session tests after
building the frontend:

```powershell
cargo test --locked -p pigeon-store --lib --test membership
cargo test --locked --manifest-path spikes/iroh/Cargo.toml --lib -- --include-ignored --test-threads=1 --exact tests::code_pair tests::relay_pair tests::interrupted_receipt tests::local_burst tests::offline_queue
cargo test --locked --manifest-path $manifest --features paired
python -B scripts/preview_install.py $desktop
```

A passing actor or installer test is **not** a WebView2 click-through or
a WAN trial. For a candidate installer, repeat the creation steps with its
installed executable. Test refusal and the wrong pin before a fresh pairing.
Send multiline Unicode in both directions, verify a receipt, revoke, close
and reopen. Check that the old code fails, that no conversation reappears,
and that navigating to an external page is blocked. Record the package hash
and results, never the invitation or message contents.
