# What the checks establish

**Not a release sign-off.** Separate processes, a second SQLite file and two CI runners are not proof of a conversation between independent machines. The automated transport experiment only binds loopback. No provider account, invitation from another person, or public relay is needed for CI.

## Repeat locally

Install the [workspace prerequisites](../README.md#verify-the-workspace) first. From the repository root:

| Command | What fails the check |
| --- | --- |
| `sh scripts/check.sh` | Formatting, Clippy warnings, Rust tests, field checklist parser tests, frontend tests, TypeScript errors or production build failure. |
| `cargo test --locked -p pigeon-cli --test restart` | A CLI save confirmed before forced process exit disappears, crosses a channel or private directory, or leaks into a new room's search. This is also in the workspace tests. |
| `sh scripts/check-loopback.sh` | Direct or isolated HTTPS-relay transport proof fails, or the explicit independent process approval/retry/revoke or refusal tests are absent or fail. See [their boundaries](../spikes/iroh/README.md). |
| `CHROMIUM=/absolute/path/to/chromium node apps/desktop/tests/preview.mjs` | After `pnpm build`, the disposable browser demo cannot complete its keyboard, mention, search or responsive-layout flow, the read-only fixture becomes interactive or stays visible past expiry, or the page tries to fetch a nonlocal resource. This is not a native window test. |

For the browser checks below, build once with `pnpm build` and set
`CHROMIUM` to an installed Chromium or Chrome executable. Each row states
what a user should experience, not a claim that the full product ships.

| Try this | Expected outcome | Check |
| --- | --- | --- |
| Send a mention before opening settings | Chat needs no login. The sample response count stays unchanged. Provider instructions do not activate a tool, request credentials or contact a service. | `node apps/desktop/tests/provider-guide-smoke.mjs` |
| Skip or replay the demo guide | Keyboard navigation, draft preservation and focus restoration work, including narrow layouts. The guide never opens over a read-only snapshot. | `node apps/desktop/tests/guide-smoke.mjs` |
| Turn on reduced motion | The carrier stays still. With motion enabled it greets once, without obscuring channel controls. | `node apps/desktop/tests/brand-smoke.mjs` |
| Approve or decline a [human chat](human-chat.md) in two terminals | On one Unix account, only peers that pass pin checks and explicit admission can exchange messages. Interrupted receipt and queue recovery are separate library checks. | `sh scripts/check-loopback.sh` |
| Paste a burst or stop the CLI just after a save | A fresh history process finds exactly the expected lines. The [local stress run](local-stress.md) also reports latency tails. | `python3 scripts/stress-local.py target/release/pigeon` after a release build |

For [host-device browser rooms](browser-relay.md), run
`node --test scripts/relay-server.test.mjs apps/desktop/tests/relay-client.mjs` and
`CHROMIUM=/absolute/path/to/chromium node apps/desktop/tests/relay-e2e.mjs`.
The click-through builds the static app and starts the relay at distinct
loopback origins. CI runs it on Linux, macOS and Windows. These checks are
not a WAN result or a native app test.

Before release, repeat keyboard navigation and reduced motion in each supported
native window with a screen reader and 200% scaling. Verify that the paused
state is announced and that every action works without the greeting. These
are manual checks, not established by headless browser tests.

Workspace jobs target Linux and macOS. Loopback jobs run separately on Linux and macOS; browser and graphical Tauri smoke run on Linux. The browser job uses the runner's installed Chrome, reports its version and closes the temporary preview. Check [the workflow](../.github/workflows/check.yml) for the actual job outcomes. A passing browser job is not a VoiceOver, WebKit, two-person, latency or privacy result.

## Field trial: pending, not run by CI

Do **not** turn the loopback fixture into a public listener. This procedure is for a future opt-in build with approved key storage, membership refresh, bounded reconnect and operator-approved relay configuration. Keep the transport gate closed until then. Never include a room code, IP address, device key, provider session or message body in a report.

1. Start with two consenting operators on different machines and networks. Use the same clean, reviewed Git revision, separate synthetic profiles and no provider. Verify the owner fingerprint independently. Assign the machines `owner` and `guest1`; label networks A and B. Repeat with a third machine, `guest2`, for the three-party run. Use a new room and random trial label each time.
2. Decline a join, verify no content is accessible, then approve a fresh join. Restart after the approval commit and check that the consumed invite stays unusable. Send in both directions and verify search and channel boundaries. Stop after receiving a committed message but before returning its receipt. On reconnect, confirm one stored copy, one authenticated receipt for the exact frame and no remaining delivery.
3. For **each** host and each route, record at least 20 synthetic sends. Observe the actual direct path, then force the approved relay with direct candidates disabled. Test a relay outage separately; do not silently downgrade to direct. Measure send to authenticated durable receipt on one monotonic clock. Record p50 and p95 in milliseconds, missing receipts and duplicate records after recovery. Do not label these round trips as one-way or rendering latency.
4. Test stale leases, revoke and restart, then confirm the former member cannot send or receive new traffic and old queues are unusable. Confirm local expiry purges the test room. With three hosts, check no pre-admission history, an authorized offline recipient reconnecting before expiry, and partition recovery requiring a current roster. Do not claim instantaneous revocation while partitioned.
5. Keep operator observations private. For each tested revision, generate a blank report outside the checkout. Replace the trial field with a random 16-character lowercase hex label unrelated to any credentials. Mark only observed checks true, set the full tested Git SHA and use `linux` or `macos`, labels A/B/C and `independentHost: true` only for separate hardware. Replace each route's null with an object containing numeric `samples`, `p50ms`, `p95ms`, `lost`, and `duplicates`.

```sh
node scripts/field-check.mjs --hosts 2 --template > ../two-host.json
node scripts/field-check.mjs --hosts 3 --template > ../three-host.json
# After real observations, in the same clean revision:
node scripts/field-check.mjs --hosts 2 --revision "$(git rev-parse HEAD)" ../two-host.json
node scripts/field-check.mjs --hosts 3 --revision "$(git rev-parse HEAD)" ../three-host.json
```

The operator checklist checks completeness and consistency only. It cannot authenticate hardware, tell if data was fabricated or decide whether latency is acceptable. Keep a field trial blocked on missing data, failures or unresolved discrepancies. Evaluate the performance targets in [SPEC §9](../SPEC.md#9-performance-availability-and-quality-targets) separately.

## Still required

- **M0/M1:** independent direct and forced-relay runs, safe key recovery, supported live chat with roster convergence, reconnect, catch-up and three-machine acceptance. Test expiry, destructive operations and support limits on each supported OS. Scale beyond the field trial to ten peers under loss before making performance claims.
- **M2:** real chat-backed UI, OS notifications, keyboard and screen-reader checks, 200% scaling, long multilingual timelines and native lifecycle tests. Simulated browser replies and a local snapshot do not count as connected chat.
- **M3/M4:** each provider and version must separately prove supported auth, containment, scoped reads, explicit consent and unchanged workers. No active worker or provider credentials in CI. Where this cannot be established, keep providers unavailable and human chat independent.
- **M5:** review upgrades, rollback, key recovery, dependency license notices, signed distribution, installer smoke, an independent security review and a consenting three-person trial. No signed build or actual field trial is implied here.

See the [security model](security.md) and [design acceptance checklist](../DESIGN.md#8-accessibility-and-qa).

## Dependency snapshot, December 12, 2026

The locked frontend including the test driver reported zero known advisories in `pnpm audit` (53 dependencies). [Cargo Audit 0.23.0](https://github.com/RustSec/rustsec/releases/tag/cargo-audit%2Fv0.23.0) checked all three independent lockfiles against [the RustSec database snapshot](https://github.com/RustSec/advisory-db/tree/9af89d8dc6de67777f9d58b78106c8add835ea2b), 1,641 advisories. The offline review used `--no-fetch --no-yanked` and no advisory ignores. It did **not** check yanked packages or licenses.

- Root and Iroh scans reported [RUSTSEC-2026-0620](https://rustsec.org/advisories/RUSTSEC-2026-0620.html) on `curve25519-dalek 4.1.3`. That version's affected AVX-512 path requires nightly. Keep the pinned stable compiler, review the backend again before toolchain changes and track a compatible dependency upgrade. The lockfile finding remains.
- Native and Iroh scans warned about [unmaintained chrono 0.4.46](https://rustsec.org/advisories/RUSTSEC-2026-0543.html), through `serde_with` and `netwatch`/`wmi` respectively. A lockfile match does not mean each optional target is compiled. Check selected features and update upstream dependencies as replacements land.

Before distribution, refresh each audit including yank checks and resolve any changed findings. These commands may exit nonzero; inspect **each** result.

```sh
pnpm audit
cargo audit --file Cargo.lock
cargo audit --file apps/desktop/src-tauri/Cargo.lock
cargo audit --file spikes/iroh/Cargo.lock
```

## Optional large-room diagnostic

Run after the locked install, with a disposable browser:

```sh
CHROMIUM=/absolute/path/to/chromium node apps/desktop/tests/large-room.mjs
```

The diagnostic builds the demo in memory with its real in-tab adapter seeded to 9,970 synthetic messages, adds 30 from the keyboard, checks virtualized row count, runs 30 distinct searches and jumps to an old result. It never writes to the normal production bundle, opens a server, or uses a real room. After dropping the first five samples per operation it reports nearest-rank p50/p95, measured from the page's Enter keydown or search input to the first animation frame where the matched row intersects the scroll viewport. Compare under the same browser version, viewport and host load. This is a DOM observation, not a GPU, database, network or real-user benchmark.
