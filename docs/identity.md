# Device key storage contract

## Room signing key (opt-in OS store)

The rooms service signs with one 32-byte Ed25519 seed per Pigeon home. By
default it stays in `teams.sqlite` (table `identity`), as before. Setting
`PIGEON_KEYCHAIN=1` for the daemon moves it into the OS secret store through
`crates/keychain`:

- **macOS:** a generic-password item in the default (login) keychain.
- **Linux:** an item in the Secret Service default collection (GNOME
  Keyring, KWallet and others) over the session D-Bus.
- **Anything else, no session bus, no default collection or a locked
  store:** the seed stays in the database. Pigeon never unlocks a store or
  creates a collection.

Each item uses service `dev.moneytosms.pigeon.device` and a random 32-hex
account, so homes never share an item. The database keeps only a reference
(`device_key`: account, public key, `pending` or `active`).

Migration copies the existing seed, so the device keeps its identity and
rooms. The legacy seed is deleted only in the same transaction that marks the
reference `active`, and only after the store returned the exact seed. A crash
leaves either the database seed or a `pending` reference that the next start
finishes or abandons. Writes are create-only and every run uses a fresh
account, so two processes never race on one item; the single `device_key`
row decides which one wins.

Once a reference is `active`, Pigeon **fails closed**. If the store is
locked, refuses, is missing or returns a different key, room requests answer
`device_key_unavailable` and the daemon logs why. The daemon stays up for
local use and retries on every room request, so unlocking the store brings
rooms back without a restart. It never makes a new identity, which
would silently drop the device from every room. Unsetting `PIGEON_KEYCHAIN`
does not move the key back. To recover, unlock the store or restore the item.

Known limits, and why this is opt-in:

- macOS uses the legacy file keychain, not the data protection keychain.
  Its access list trusts the binary that created the item, so an unsigned or
  rebuilt binary may show the system "allow access" prompt after an upgrade.
  Choosing Deny leaves rooms unavailable until access is allowed. The gates
  below still need a signed build with its own access group.
- Secret Service has no per-app isolation: any process in the desktop
  session can read the item, as it can read the 0600 database. The gain is
  that the seed is no longer stored in plain text on disk or in backups of
  the Pigeon home.
- `PRAGMA secure_delete` clears the old seed from the database file, but
  journals, backups and earlier copies of `teams.sqlite` may still hold it.
- With a session bus but no secrets provider, D-Bus activation may delay the
  first room request while the lookup times out.

Tests use an in-memory store (`cargo test -p pigeon-rooms`). CI also runs
`cargo test -p pigeon-keychain -- --ignored` against a throwaway GNOME
Keyring and a throwaway macOS keychain; never run it against a real store.

## Vault contract (separate, not wired)

**Not an OS keychain implementation.** `pigeon-identity` has no enabled
platform backend. `Vault::system()` returns `Error::Unavailable` on every
platform. A private, test-only memory backend exercises this contract. It is
separate from the room signing key above.

## Intended local lifecycle

- A trusted setup flow generates a random 16-byte scope. A display name,
  room ID, invitation, network claim or provider account is not a scope.
- `Vault::create` generates independent 32-byte signing and transport seeds
  using the OS RNG. One atomic insert must fail if that scope already exists.
  Creation only returns a working identity after reading back **both** keys
  and checking their public pin.
- Save the public `Pin` (scope, signing key, transport key) in trusted local
  state independent of the vault record. On restart call `open(pin)`, never
  `create`. If initial read-back failed, `Unconfirmed(pin)` permits a later
  pinned retry. Never overwrite, silently rotate or accept a peer's pin as
  recovery. Loss of the trusted pin requires an explicit recovery design.
- `Identity` exposes only its public pin, typed lease issuance and typed
  human-event sealing. The caller still enforces room approval and policy.
  There is no generic signing, transport-key export or network API. An
  actual transport handoff needs a separate reviewed integration.

The private record is exactly 91 bytes: ASCII `PGVAULT` plus NUL, version
1, scope (16), purpose 1, signing seed (32), purpose 2, transport seed (32).
It is **secret material, not ciphertext**. It may only cross the private
boundary into an approved OS secure store. Never place it in SQLite, files,
wire frames, logs or a webview. The decoder rejects invalid size, labels,
version, scope, reused keys, zero seeds and pin mismatches. Buffer wiping
and signing-key zeroization reduce accidental retention but do not guarantee
absence from copies, snapshots, swap or a compromised process.

## Release gates

Before enabling an adapter, verify a fixed application namespace, the
intended OS user and access controls, non-synchronizing storage, create-only
atomicity under concurrent processes, lock/denial behavior, bounded exact
binary reads and recovery after a crash. Confirm no fallback to plaintext,
another account, helper commands or an ephemeral replacement. Test on each
supported platform with disposable credentials and no real user secrets.

Run `cargo test --locked -p pigeon-identity`. These tests cover the contract
and fail-closed public entry point only, not OS persistence.

## Platform validation runbook

**Runs today, without a login or vault access.** From the repo root on each
CI host (Ubuntu 24.04 and macOS 15), run:

```sh
cargo test --locked -p pigeon-identity --lib
cargo test --locked -p pigeon-identity --test identity no_backend_means_no_keys -- --exact
```

Expect five synthetic contract tests and one public-path test, with no
prompts. The race is between two threads in a mock, not OS processes.
A green result is not permission to enable either adapter. Run the separate
[offline Iroh key-format check](device-field-gate.md) before a field trial.

**Runs in CI for the opt-in room key store.** The Checks workflow's
`keychain` job runs `cargo test --locked -p pigeon-keychain -- --ignored`
against a disposable GNOME Keyring on a private session bus (Ubuntu 24.04)
and a temporary unlocked legacy keychain (macOS 15). That covers create-only storing
and reading back the seed for `PIGEON_KEYCHAIN=1`. It does not verify
app isolation: the runner is unsigned and the macOS store is the legacy file
keychain.

**Next: signed, isolated platform trials, not run yet.** Run outside normal
PR jobs, in a fresh test account or VM with no user credentials. Use a
dedicated test-only service namespace and a random scope per run. Only
access the exact item created for this run. Do not enumerate accounts or
change the default vault, search list or lock state of a real session.

- **macOS:** Use a signed test host with its own verified access group.
  Target the [data protection keychain](https://developer.apple.com/documentation/technotes/tn3137-on-mac-keychains)
  explicitly, with synchronization disabled and a device-only accessibility
  class. Use a generic-password item with fixed service and scope as account.
  Use insertion only: map [duplicate item](https://developer.apple.com/documentation/security/errSecDuplicateItem)
  to conflict, never update. Disable authentication UI. An unsigned runner
  test or temporary legacy file keychain does not verify app isolation.
- **Linux:** Start an isolated session bus and disposable test collection,
  never the desktop's default service. Require a documented atomic
  create-if-absent guarantee and app isolation from the selected backend.
  [Secret Service CreateItem](https://specifications.freedesktop.org/secret-service/latest/org.freedesktop.Secret.Collection.html)
  gives a replacement flag, not a portable uniqueness guarantee. Searching
  then inserting races; do not ship on that basis. Reject any returned
  [prompt](https://specifications.freedesktop.org/secret-service/latest/prompts.html)
  without interacting. No suitable provider means unavailable.

**Pass criteria for each backend:** Race two independently launched test
processes for one scope. Exactly one must create it, the other must get a
conflict, and a fresh process must reopen the winning public pin. Stop the
creator after insertion but before read-back and verify a pinned retry,
not replacement. Check a locked or denied test store, an unrelated test
app, malformed lengths and an unavailable service: none may return an
identity, prompt, mutate the record or switch backends. Destroy only the
test item or discard the VM. Record OS, adapter version, signing/isolation
mode and pass/fail per case, never the record, keys or account identifiers.
