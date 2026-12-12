# Windows pairing: what the checks prove

A native window is not a paired room. No Windows room listener or writable
store is enabled by these checks. Run from the repository root with the pinned
Rust toolchain and a Windows C build toolchain for bundled SQLite:

```powershell
cargo test --locked -p pigeon-core -p pigeon-net
cargo test --locked -p pigeon-store --test membership
cargo run --locked --manifest-path spikes/iroh/Cargo.toml --bin pigeon-iroh-proof
```

On Windows require **four** membership tests, including the explicit rejection
of a private store before file creation. The last command is a disposable
single-process signed-message proof over both direct IPv4 loopback and a
local HTTPS relay. It is not an invitation, desktop, outbox, restart or WAN
test. Do not count a zero-test target as a pass. The pinned
[Iroh 1.7.0 source](https://github.com/n0-computer/iroh/blob/v1.7.0/iroh/src/endpoint.rs)
includes a Windows socket regression test, but upstream coverage cannot establish
that this build works on Windows.

## Why the room is still gated

- The [chat library](../spikes/iroh/src/lib.rs) is Unix-only. The file handoff
  uses Unix ownership, modes and no-follow checks. Keep those helpers gated.
  The code handoff can be separated from them without changing the pin,
  authenticated port, guest approval or one-shot secret. **It does not remove
  the need for a private store.**
- [Store::open](../crates/store/src/lib.rs) rejects unsupported platforms.
  The inbox and sender each open the same private database, require WAL and
  FULL synchronization, and acknowledge only after a transaction commits.
  The [negative control](../crates/store/tests/membership.rs) demonstrates on
  bundled SQLite that two anonymous memory handles see separate schemas and
  requesting WAL returns `memory`. Even a named shared memory database loses
  its state when the last handle closes. It cannot silently stand in for the
  same receipt and recovery contract. See [SQLite memory databases](https://www.sqlite.org/inmemorydb.html)
  and [journal modes](https://www.sqlite.org/pragma.html#pragma_journal_mode).
- Do not substitute a default temporary folder or read-only flag for permission
  checks. [Windows inherits ACLs from the parent by default](https://learn.microsoft.com/en-us/windows/win32/fileio/file-security-and-access-rights).

## Smallest compatible implementation

1. Keep the code-only desktop route and audited loopback binding. Add a
   separately reviewed Windows storage adapter using a safe OS binding. Create
   an unpredictable per-session directory under a trusted local parent with
   a restrictive, inheritable access policy **at creation**. Validate ownership,
   effective access and file identity for the directory, database and every
   journal/WAL/shared-memory sidecar. Refuse unsupported filesystems, reparse
   points, multiple file links and unsafe inherited access. Protect the handle
   to pathname transition when SQLite reopens the file. Fail closed on doubt.
2. On a Windows runner test the permission failures above, sidecar creation,
   rollback, shared visibility, two-process approval, rejection, duplicate
   retry after a lost receipt, revocation, expiry and cleanup after both handles
   close. Verify no spill after ordinary exit; document abrupt-exit remnants.
   A process restart still cannot recover ephemeral signing identities.
3. Only after those gates, exercise two isolated WebView2 instances with the
   same synthetic duplex test as Linux. Do not enable a browser bridge or
   public relay as a cross-platform shortcut.
