# Milestone 1: One Pigeon

Pigeon has one Rust daemon per owner. Desktop, local web, CLI and TUI are clients. The browser guest is an unprivileged room peer and does not expose an owner daemon or provider. This plan tracks implementation and evidence separately. See the [issue acceptance ledger](milestone-1-status.md) for what still needs verification.

| Lane | Owns | Integration gate |
| --- | --- | --- |
| 1. Foundation | #2, daemon, IPC, persistence and provider contract | Real CLI send, tail, subscription and restart; socket private; fake provider opt-in only. |
| 2. Transport | #8, #12, #17, reused Iroh room protocol for native and browser | One link, host approval, two then three peers, catch-up and revocation before browser interoperability. |
| 3. Providers A | #4 and #5, Claude Code and Codex | Vendor-supported existing sign-in, scoped read, cancel and non-mutating session observation. |
| 4. Providers B | #6 and #7, OpenCode and Antigravity | Same capability contract. Unsupported permissions must fail closed. |
| 5. Desktop | #3, #9, #10, #11, #16 | Real room and onboarding, split timeline, accessible mention picker, private dashboard and one UI for local web. |
| 6. Lean and distribution | #15 and #18; coordinate removal with the orchestrator | Desktop-free build, CLI/TUI share the daemon, checksum verification and install/upgrade/uninstall smoke tests. |
| Orchestrator | #13, #14, #19, #20 and cross-lane integration | Wire approved questions before trust; preserve tests while replacing previews; maintain the evidence record. |

## Merge order

1. Freeze the IPC and provider shapes with #2. Merge isolated provider and client implementations only against that contract.
2. Prove local CLI and desktop interoperability. Add two receipts over Iroh, then group delivery, and only then browser guests sharing that same protocol.
3. Prove approval-only asks first. Auto-reply is off by default and requires an explicit teammate and project grant, a provider capable of enforced containment, rate limits, and a final policy check before send.
4. Exercise exact packaged candidates and replace old previews only when their replacements pass. Do not use the old browser protocol or sample UI to mark a milestone issue done.
5. Record the #20 field trial on two physical machines on separate networks, using real owner sign-ins and disposable projects. Record package hash, revision, versions and pass/fail, not credentials, invite links, raw content or transcripts. A mocked provider, synthetic relay or loopback job never substitutes for this trial.

## Verification rules

Confirm that normal app launch has no sample data, only previously approved people are admitted, peer names never convey authority, and revoked people cannot receive new messages. Verify private project and dashboard actions cannot leak to room peers. Verify that untrusted room text cannot alter a provider's tools, project, trust scope or egress. Approvals do not waive filesystem boundaries. Fail closed if a vendor interface cannot satisfy them. Never examine private credential stores to infer readiness.
