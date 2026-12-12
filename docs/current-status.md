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
| Exchange real messages in a terminal | [Two-terminal instructions](human-chat.md) for the [separate chat executable](../spikes/iroh/src/bin/chat.rs) | Two disposable identities on one Unix account and computer, explicit approval, encrypted loopback. Plain terminal or opt-in `--tui`; neither connects to the desktop. |

The Windows native sample does not access local room files or join a real room. See the [Windows pairing gate](windows-pairing.md) and [browser transport evidence](browser-transport.md) before treating either as a production chat client.

## What is still missing?

| Gate | Evidence today | Required before accepting |
| --- | --- | --- |
| M0 · feasibility | Direct and forced relay on loopback; [provider readiness checks](providers.md) use invented facts. | Separate networks, verified existing-auth and restricted tools on both OSes, uninterrupted independent worker. |
| M1 · human chat | [Signed admission](membership.md), receipt recovery and local persistence tested separately. | One three-machine flow with durable [device identity](identity.md), expiring invites, channels, mentions, reconnect, search and deletion. |
| M2 · desktop | Sample timeline, topics, mentions, settings and keyboard checks. The opt-in desktop path uses the actual local human-room engine with independent pins, approval and delivery state. | Multi-device Create/Join, reconnect UX, notifications, local health/evidence, and complete screen-reader and scaling checks. |
| M3 · read-only agent | Setup instructions only. No adapter runs. | Scoped session discovery, verified containment, fresh sourced answers and working chat on failed auth. |
| M4 · consultation | No live worker consultation. | Approved isolated fork or snapshot, cancellation, budgets and proof the worker is unchanged. |
| M5 · release | [Automated checks](verification.md), local stress runs and Linux native smoke. | Partition and recovery trials, independent security review, signed packages, installer tests and a real three-person trial. |

## Next product gate

The first [two-window Linux acceptance run](https://github.com/moneytosms/pigeon/actions/runs/48977748510/job/150643043801) approved an invite, exchanged messages both ways and showed both receipts. That was one isolated host, not a successful WAN trial.

First verify the same Create/Join flow in two fresh native windows: separate
pins, approval, one message in each direction, actual delivery state, and a
clean leave. The opt-in same-computer path is the starting point; do not count
it as a LAN, WAN or three-person trial. Separate devices require approved
transport and key storage, followed by an install-to-first-message test with
new users. The two-minute target is unverified. Keep agents optional.
