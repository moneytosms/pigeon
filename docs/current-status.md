# What can I use today?

Review of the draft preview against
[SPEC §10](../SPEC.md#10-implementation-plan-and-acceptance-gates) and
[DESIGN §§6–8](../DESIGN.md#6-main-screens-and-flows). **No complete milestone
has passed yet.** Green tests cover the preview, not the full product.

| If you want to… | Start here | Boundary |
| --- | --- | --- |
| Explore the interface | [Browser-only build](../README.md#explore-the-browser-demo) or [Tauri desktop window](../apps/desktop/src-tauri/README.md) | Both use the same React sample. Browser builds exclude native pairing and snapshot entry points. Reload clears the sample. |
| Start a live browser trial | [Browser and server room preview](live-room-preview.md), `pnpm room:live` | Separate loopback-only service; tab rooms and ciphertext-mailbox rooms have different lifecycle rules. No public URL, internet relay or durable history. |
| Start a browser room owned by your tab | [Host-device relay preview](browser-relay.md) | Separate static app and encrypted relay. The host admits participants and must stay online; no public relay or cross-network trial yet. |
| Read saved messages in a window | [Native snapshot](../apps/desktop/src-tauri/src/main.rs) | A pipe supplies a single read-only channel snapshot. No live updates or replies. |
| Write, search and reopen local history | [Main CLI](../crates/cli/src/main.rs), `pigeon local` and `pigeon history` | One writer, not peer chat. Local SQLite contents are not encrypted. |
| Pair two desktop windows | [Experimental Tauri paired mode](../apps/desktop/src-tauri/README.md#opt-in-to-live-local-pairing) | Explicitly opt in at launch. One human-only, same-computer room, temporary keys, verified pins and no provider. No WAN or agent control. |
| Pair native interfaces on a configured relay | [Desktop relay mode](../apps/desktop/src-tauri/README.md#pair-devices-through-a-native-relay) and [native relay guide](human-chat.md#opt-in-two-devices-via-an-approved-iroh-relay) | Opt-in Unix pair. Both endpoints connect to the same trusted Iroh relay, not the browser relay. No public endpoint configured or separate-network trial yet. |
| Test an installed desktop preview | [Installer checks](preview-install.md) | Disposable private packages; Windows is a sample only. No published or signed installers. |
| Review a consultation or inspect provider readiness | [Private consultation](consultation-preview.md) and [Codex login check](providers.md#check-a-local-codex-login-optional) | Fixed local decision aid, no worker access, model, or room post; the optional login diagnostic cannot enable execution. |
| Exchange real messages in a terminal | [Two-terminal instructions](human-chat.md) for the [separate chat executable](../spikes/iroh/src/bin/chat.rs) | Two disposable identities on one Unix account and computer, explicit approval, encrypted loopback. Plain terminal or opt-in `--tui`; local invite formats are distinct from desktop. |

The Windows native sample does not access local room files or join a real room. See the [Windows pairing gate](windows-pairing.md) and [browser transport evidence](browser-transport.md) before treating either as a production chat client.

## What is still missing?

| Gate | Evidence today | Required before accepting |
| --- | --- | --- |
| M0 · feasibility | Direct and forced relay on loopback; [provider readiness checks](providers.md) use invented facts. | Separate networks, verified existing-auth and restricted tools on both OSes, uninterrupted independent worker. |
| M1 · human chat | [Signed admission](membership.md), receipt recovery and local persistence tested separately. | One three-machine flow with durable [device identity](identity.md), expiring invites, channels, mentions, reconnect, search and deletion. |
| M2 · desktop | Sample UI and a real local human-room engine. The relay path passed two distinct cryptographic endpoints on one machine; desktop relay UI has separate fixture coverage. | Multi-device Create/Join, reconnect UX, notifications, local health/evidence, and complete screen-reader and scaling checks. |
| M3 · read-only agent | Owner-initiated Codex login-check implementation, tested with an inert substitute. No live account or agent execution verified. | Scoped session discovery, verified containment, fresh sourced answers and working chat on failed auth. |
| M4 · consultation | Bounded local snapshot, approval, cancellation and private result in preview. No live worker consultation. | Approved isolated fork or snapshot, cancellation, budgets and proof the worker is unchanged. |
| M5 · release | [Automated checks](verification.md), local stress runs and Linux native smoke. | Partition and recovery trials, independent security review, signed packages, installer tests and a real three-person trial. |

Before changing any milestone to complete, use the
[platform and provider acceptance checklist](parity-checklist.md). Record
what the packaged build actually did, not just what compiled or what
a test double reported.

## Next product gate

The first [two-window Linux acceptance run](https://github.com/moneytosms/pigeon/actions/runs/48977748510/job/150643043801) approved an invite, exchanged messages both ways and showed both receipts. That was one isolated host, not a successful WAN trial.

First verify the same Create/Join flow in two fresh native windows: separate
pins, approval, one message in each direction, actual delivery state, and a
clean leave. The opt-in same-computer path is the starting point; do not count
it as a LAN, WAN or three-person trial. Separate devices require approved
transport and key storage, followed by an install-to-first-message test with
new users. The two-minute target is unverified. Keep agents optional.
