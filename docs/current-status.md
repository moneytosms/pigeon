# What can I use today?

Review of [aa1ad80](https://github.com/moneytosms/pigeon/tree/aa1ad80) against
[SPEC §10](../SPEC.md#10-implementation-plan-and-acceptance-gates) and
[DESIGN §§6–8](../DESIGN.md#6-main-screens-and-flows). **No complete milestone
has passed yet.** Green tests cover the preview, not the full product.

| If you want to… | Start here | Boundary |
| --- | --- | --- |
| Explore the interface | [Browser demo](../README.md#explore-the-browser-demo) or [Tauri desktop window](../apps/desktop/src-tauri/README.md) | Both use the [same React sample](../apps/desktop/src/main.tsx). The optional guide teaches sample interactions. Reload clears them. |
| Read saved messages in a window | [Native snapshot](../apps/desktop/src-tauri/src/main.rs) | A pipe supplies a single read-only channel snapshot. No live updates or replies. |
| Write, search and reopen local history | [Main CLI](../crates/cli/src/main.rs), `pigeon local` and `pigeon history` | One writer, not peer chat. Local SQLite contents are not encrypted. |
| Exchange real messages | [Two-terminal instructions](human-chat.md) for the [separate chat executable](../spikes/iroh/src/bin/chat.rs) | Two disposable identities on one Unix account and computer, explicit approval, encrypted loopback. Plain terminal or opt-in `--tui`; neither connects to the desktop. |

## What is still missing?

| Gate | Evidence today | Required before accepting |
| --- | --- | --- |
| M0 · feasibility | Direct and forced relay on loopback; [provider readiness checks](providers.md) use invented facts. | Separate networks, verified existing-auth and restricted tools on both OSes, uninterrupted independent worker. |
| M1 · human chat | [Signed admission](membership.md), receipt recovery and local persistence tested separately. | One three-machine flow with durable [device identity](identity.md), expiring invites, channels, mentions, reconnect, search and deletion. |
| M2 · desktop | Sample timeline, topics, mentions, settings, keyboard and reduced-motion checks. | Real create/join and messaging, notification states, local health/evidence, screen reader and scaling checks. |
| M3 · read-only agent | Setup instructions only. No adapter runs. | Scoped session discovery, verified containment, fresh sourced answers and working chat on failed auth. |
| M4 · consultation | No live worker consultation. | Approved isolated fork or snapshot, cancellation, budgets and proof the worker is unchanged. |
| M5 · release | [Automated checks](verification.md), local stress runs and Linux native smoke. | Partition and recovery trials, independent security review, signed packages, installer tests and a real three-person trial. |

## First product test to unlock

1. Let two fresh desktop windows choose **Create** and **Join**, with a local
   display name, expiry, host fingerprint and explicit approval. Keep the
   sample separately labeled. No provider step or API key.
2. Use the existing human chat path behind a narrow native interface. Confirm
   one message each way, show pending versus delivered, and test refusal,
   disconnect and expiry. Do not expose raw keys or arbitrary commands.
3. Repeat on separate devices only after secure identity and transport gates
   pass. Time install to first message with new users. The two-minute target
   is unverified. Keep agent activation separate from chat.
