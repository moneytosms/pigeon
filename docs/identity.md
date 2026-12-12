# Device key storage contract

**Not an OS keychain implementation.** `pigeon-identity` has no enabled
platform backend. `Vault::system()` returns `Error::Unavailable` on every
platform. A private, test-only memory backend exercises this contract. Nothing
here changes the runtime: the separate local demo still uses disposable keys.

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

**Next: disposable platform trials, not implemented.** Run outside normal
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
