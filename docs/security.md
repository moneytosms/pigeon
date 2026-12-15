# Security boundary of the development preview

**Use fictional data only.** The history CLI writes plaintext SQLite. The browser demo is a separate in-memory simulation. For actual paired sessions, distinguish the [browser and native message paths](architecture.md). Never paste credentials, real invitations or project transcripts into the preview. No provider login is required.

## What has actually been exercised

“Local” describes running code, not a deployed service. “Fixture” means controlled keys, clocks, peers or example conversations. A passing component test is not an end-to-end guarantee.

| Boundary | Evidence | Not established |
| --- | --- | --- |
| CLI and daemon | Local Linux: start a fresh owner, save a signed message, search, change channels and read local history. The daemon is an in-process library, not a listener. | Persistent identity, device recovery, network delivery, remote authorization |
| Message codec | Local: strict Ed25519 verification, size limits, version, role, transport key, room, channel, epoch and exclusive lease expiry. Only human text is supported. | Signatures do not prove a human typed a message. No machine-generated reply authority. |
| Admission | Local libraries and fixture: signed invitations, a separate owner pin and explicit approval. A signed roster and spent-invite marker commit together. | Process restart invalidates outstanding invitations; no secure identity recovery or shared approval service. |
| Storage | Local SQLite: atomic insert, search index and outbox, collision rejection, duplicate receipt, signed roster and revocation, bounded reads and logical expiry purge. | No encrypted database, forensic erasure or automatic offline cleanup. |
| Transport | Fixtures: [direct and forced relay](../spikes/iroh/README.md) on loopback. Separate processes verify lost-ACK recovery, invite refusal, revocation and frame-bound receipts. | No public relay, production listener, independent networks or guaranteed route privacy. |
| Desktop | Browser and desktop samples are fixtures. Unix snapshots use a bounded read-only pipe. A separate paired build grants a narrow command to its local window and uses volatile sessions. | The snapshot pipe is not authenticated IPC. No persistent pairing, verified OS credential vault or production installer. |
| Provider policy | Local: simulated admission, cancellation, rate limits and timeout. Provider authorization always denies. Evidence metadata cannot be sent to a room or provider through this gate. | An [optional login diagnostic](providers.md) is separate. No verified live provider confinement, session discovery or automatic reply. |

Linux x86-64 is the local validation target. Unix permission checks are not macOS runtime evidence. Non-Unix file-backed storage fails closed. [Windows code pairing](windows-pairing.md) uses a process-only store. The native preview and transport experiment require separate checks; the root Rust suite does not exercise their platform runtimes.

## Local handling

- Use a new private directory under a trusted parent. The Unix store checks ownership, group/other permissions, file type and hard-link count and requests SQLite no-follow. These checks do not defend against an attacker controlling a parent directory or the same OS account. Do not put state in a checkout, synced directory or shared temporary path.
- Demo cleanup on normal exit is not crash recovery. Persistent history remains on disk after closing. The local session runs maintenance while active and on reopening; expiry cannot remove files while Pigeon is stopped. Backups, terminal scrollback, journals and prior copies may survive. Use OS disk encryption.
- The room signing seed stays in the private database unless `PIGEON_KEYCHAIN=1` moves it to the OS secret store; see [device key storage](identity.md). Once moved, a locked or missing store stops rooms instead of making a new identity.
- Each local session gets fresh signing material. Seed buffers and invitation wrappers use zeroizing storage, not a guarantee against copies, swap, crash dumps or clipboard history. Never log encoded invitations or message bodies. A room ID is a selector, not authentication.
- Treat chat, mentions, display names and model text as data. Do not convert visible text into trusted member IDs, execute pasted strings, fetch embedded URLs or expose native commands to the demo. A CSP is defense in depth, not IPC authorization.

## Required before enabling live traffic

1. **Bind the connection.** Obtain peer keys from authenticated transport, never from the message body. Verify a full owner key by an independent channel. Keep the persisted roster, approval consumption and monotonic epoch on the same authority. Refuse stale or missing state, clock rollback and uncertain recovery. Revalidate channel access for both sides on every frame.
2. **Serialize revocation and receipt.** A verified frame is a point-in-time result. The durable store serializes receipt and revocation writes. The live runtime must still recheck before dispatch and close connections when the local roster changes. Revocation must close streams, cancel queued work and remove deliveries. Test revocation between verification and commit and after restart. Never silently re-sign expired work.
3. **Acknowledge only committed data.** Queue before writing to transport. After a successful transaction, ACK insertion or an exact duplicate, never a conflict or failed commit. Authenticate the peer and bind room, recipient and event to the pending delivery. Never accept arbitrary IDs from UI or wire as authorization. Test a crash after commit but before ACK: retry must yield one row, the same audience and no second wake. Stream completion is not an ACK.
4. **Bound work.** Cap reads before allocation, concurrent streams, per-peer bytes, retries, outstanding approvals, disk usage and catch-up ranges. Test slow peers, reconnect, late events, clock changes and lease rollover. Do not surface pre-admission history by default. Verify relay-only behavior on independent networks. Relays can observe metadata.
5. **Keep providers off by default.** Before enabling any adapter, verify OS containment and auth compatibility separately per platform/version. Require scoped, race-safe read access, no inherited project hooks or unrestricted tools, independent outbound review, cancellation and no changes to active workers. Test only with synthetic data in CI. Missing proof must leave chat human-only.
6. **Audit distribution separately.** Review root, native, frontend and experiment lockfiles independently for advisories, licenses and required notices, including bundled native libraries. A Linux Cargo metadata check covers declared licenses only, not all targets, bundled code or redistribution rights. Confirm the repository license with its owner before publishing. Require platform tests and independent security review before privacy claims.

## Update check

A copy installed from a published release asks GitHub's release page for the newest tag at most once a day, from the daemon, and caches the answer in `~/.pigeon/update.json`. The request carries no room data, key or account. Development builds and `--from-dir` installs never make it, and `PIGEON_UPDATE_CHECK=0` turns it off. `pigeon update` runs the installer that shipped inside the running binary, which checks each package's SHA-256 before it replaces anything.

## Repeatable local checks

From the root with locked dependencies installed:

```sh
cargo test --workspace --locked
printf 'hello\n/search hello\n/switch frontend\n/recent\n/quit\n' | cargo run --locked --bin pigeon -- demo
```

Expect one result in general and no messages in frontend. These checks use no credentials. For the separate loopback test and its limits, see the [transport notes](../spikes/iroh/README.md).

## Dependency checks for maintainers

The **Dependency audit** workflow runs `cargo deny check advisories` on all four Cargo workspaces (root, desktop, guest, Iroh spike) and `pnpm audit` on the lockfile. It runs when a manifest, lockfile or the toolchain changes, on every push to `main`, and every Monday, so a new advisory against an unchanged dependency still fails a run. Dependabot opens grouped weekly updates for Actions, Cargo and npm. Exceptions live in `deny.toml`, each with the reason Pigeon is not affected.

Still run `pnpm audit` and `cargo deny check advisories` yourself before distributing, and inspect all matching version ranges and target conditions. Do not treat a clean report as proof of safety. In particular:

- **Remediated in the root lockfile:** `rusqlite` 0.41.1 now uses `libsqlite3-sys` 0.39.1 with bundled SQLite 3.54.1, above the 3.54.0 fix threshold ([RUSTSEC-2026-0459](https://rustsec.org/advisories/RUSTSEC-2026-0459.html)). Never open state supplied by a less trusted party. Recheck WAL, reopen, isolation, FTS and purge after upgrades.
- The pinned **stable Rust 1.100.1** build avoids this specific backend condition. For `curve25519-dalek` 4.1.3 the affected AVX-512 implementation requires a nightly build ([RUSTSEC-2026-0620](https://rustsec.org/advisories/RUSTSEC-2026-0620.html)). Review the backend again on every toolchain or crypto dependency change. `deny.toml` lists this one advisory as an exception, and the audit workflow fails if `rust-toolchain.toml` stops being a pinned stable release or a `.cargo` config mentions the AVX-512 backend, so the exception cannot outlive its reason.

See the [separate lockfile audit and unresolved findings](verification.md#dependency-snapshot-december-12-2026). Repeat all three audits before distributing; the default workspace checks do not include an advisory review.

## Release integrity

Every asset of a tagged release (packages, `.sha256` files, `SHA256SUMS`, `install.py`) carries a [GitHub build provenance attestation](https://docs.github.com/actions/security-for-github-actions/using-artifact-attestations) signed through Sigstore with no stored key. It proves the file was built by this repository's Release workflow from the tagged commit. `install.py` checks SHA-256 but not provenance, because the checksum comes from the same release. To check provenance yourself:

```sh
gh attestation verify pigeon-desktop-macos-arm64.zip --repo moneytosms/pigeon
```

macOS executables are signed with a Developer ID and the hardened runtime, and both macOS packages are notarized, **only when these repository secrets exist** (Settings → Secrets and variables → Actions). Without them the release builds unsigned, as before, and the job log says signing was skipped:

| Secret | What it holds |
| --- | --- |
| `APPLE_CERTIFICATE_P12_BASE64` | A *Developer ID Application* certificate and its private key, exported as `.p12` and base64-encoded |
| `APPLE_CERTIFICATE_PASSWORD` | The password chosen when exporting that `.p12` |
| `APPLE_SIGNING_IDENTITY` | The certificate's name, for example `Developer ID Application: Your Name (TEAMID)` |
| `APPLE_ID` | The Apple ID email used for notarization (optional; skip all three to sign without notarizing) |
| `APPLE_TEAM_ID` | The 10-character team ID |
| `APPLE_APP_PASSWORD` | An app-specific password for that Apple ID |

The certificate needs a paid Apple Developer Program membership. Signing covers the two Mach-O executables; the `Pigeon.app` wrapper that `build-distribution.py` writes is not bundle-signed yet. Linux packages have no platform signature; rely on the attestation and SHA-256. State the signing status in each release's changelog entry.
