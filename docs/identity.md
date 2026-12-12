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
