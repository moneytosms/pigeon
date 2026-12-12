# Transport decision: a room for one conversation

**Decision, 12 December 2026:** Keep Iroh 1.7.0 for the next native
human-chat trial. Do not introduce a second network stack or a hosted
mailbox yet. This is a recommendation, not a deployment or a claim that
Iroh beats the alternatives on latency. No real-world comparison has run.

The [spike](../spikes/iroh/README.md) has exercised encrypted direct and
forced relay traffic on loopback. A separate two-process loopback exercise
covers admission, signed durable receipts, lost replies and revocation. A
local HTTPS relay does **not** establish connectivity through a corporate
proxy, and two processes do not establish separate-device delivery.

## What a throwaway room should mean

Choose **Just chat**. Set an expiry, then create a one-use invitation.
The guest independently checks the owner fingerprint; the owner approves
that guest's device. Show who can join, how long the room lasts and what
happens if the owner leaves. No workspace selection, provider detection,
session indexing, model calls or tool permissions. A message containing an
agent mention is ordinary text. Enforce that in the native runtime, not
just by hiding buttons.

Use pairwise connections between approved devices. The owner controls
membership but need not forward the conversation. At ten members that
means at most 45 distinct pairs and nine sends per broadcast. Parallelize
within a bounded budget: one offline recipient must not stall the rest.
Show **saved here**, **received by 3 of 4**, or **waiting for owner**.
A transport ACK, a relay accepting bytes and a person reading a message
are three different things. Only a verified [application receipt](receipts.md)
counts toward delivery.

This is a temporary **room**, not an always-on server. Connected members
can talk within their authorization window; new admissions require the
owner, and reconnects need current authenticated membership. A cached
snapshot cannot prove that a newer revocation does not exist. The current
[roster](membership.md) pauses at the earliest lease expiry (at most one
hour), even if the room lasts a day. Renewal or revocation invalidates the
old delivery queue. Surface undelivered messages; do not silently send
them again under a new audience or epoch. Partitions delay revocation.
There is no delivery guarantee when peers never overlap online.

Room expiry stops new traffic and should trigger local cleanup on a timer
and at startup. It cannot recall screenshots or erase backups. SQLite here
is not encrypted. A future **memory-only** option would have to exclude
search indexes, logs and disk queues too, and could not promise recovery
after a crash. Do not describe the current preview as that option.

## Connection policy

The [locked dependencies](../spikes/iroh/Cargo.lock) identify the versions.
The source links below refer to the upstream commit recorded in both
published 1.7.0 crates, not a moving default branch.

| User choice | Route and failure behavior |
| --- | --- |
| Automatic, after disclosing peer IP visibility | Use an approved relay to connect while negotiating a direct path if permitted. Reuse the connection. Direct is often a shorter route, not necessarily faster. Show the observed route, including transitions or unknown state. |
| Relay only | Disable IP transports and direct candidate sharing **before** discovery or invitation creation. Allow only configured trusted relay addresses. If the relay fails, pause. Never silently try direct or a public relay. |
| Private LAN trial | Explicitly bind the intended interface, no public discovery, relay or port mapping. Unreachable means unavailable. Do not ask people to turn off a firewall. |

Start with the [Minimal preset](https://github.com/n0-computer/iroh/blob/21eba9a79aacee3542db5ca2e820c8414e36f26f/iroh/src/endpoint/presets.rs),
configure [transports and address lookup](https://github.com/n0-computer/iroh/blob/21eba9a79aacee3542db5ca2e820c8414e36f26f/iroh/src/endpoint.rs)
explicitly, and observe [connection paths](https://github.com/n0-computer/iroh/blob/21eba9a79aacee3542db5ca2e820c8414e36f26f/iroh/src/endpoint/connection.rs).
Do not infer relay use from relay availability. A secure
[WebSocket relay connection](https://github.com/n0-computer/iroh/blob/21eba9a79aacee3542db5ca2e820c8414e36f26f/iroh-relay/src/client.rs)
may work where direct UDP fails. A proxy can still refuse the upgrade,
impose idle limits or interrupt long-lived connections. A relay adds a hop
and may add queueing or TCP stalls under loss. Validate its certificate,
availability, cost, quotas and retention policy before relying on it.

[Iroh authenticates endpoints](https://github.com/n0-computer/iroh/blob/21eba9a79aacee3542db5ca2e820c8414e36f26f/iroh/src/lib.rs),
not names or room rights. Relayed QUIC payloads remain encrypted between
peers. The operator can still observe routing identifiers, client IPs,
timing and volume. Reused endpoint IDs can link sessions. Relay-only is
not anonymity, and switching modes cannot undo an earlier address
disclosure. Keep discovery, invitation secrets and route details out of
analytics. Do not claim protection from a compromised endpoint.

## What would change the decision?

| Alternative | When it wins | What Pigeon still has to solve |
| --- | --- | --- |
| [WebRTC data channels](https://www.rfc-editor.org/rfc/rfc8831.html) with [TURN](https://www.rfc-editor.org/rfc/rfc8656.html) | Browser guests are essential. SCTP over DTLS with ICE supports reliable data channels and relayed paths. | Authenticate signaling and fingerprints, operate TURN, constrain candidate disclosure and test browser lifecycle. ICE and signaling affect cold joins. A native Rust app gains little from adding that stack today. |
| [libp2p Circuit Relay v2](https://github.com/libp2p/specs/blob/master/relay/circuit-v2.md) | Interoperability with an existing libp2p deployment matters. | Secure the endpoint channel, refresh relay reservations and handle duration or byte limits. Discovery and routing choices add operational work; no automatic room policy or mailbox. |
| [Matrix client-server API v1.19](https://spec.matrix.org/v1.19/client-server-api/) with encrypted rooms | Persistent cross-device sync and offline history outweigh account-free setup. | Operate or trust homeservers for availability and metadata; handle device verification, Megolm key rotation, replay indices and history access. Server sync is not a recipient commit. |
| [SimpleX messaging queues](https://github.com/simplex-chat/simplexmq/blob/stable/protocol/simplex-messaging.md) | Asynchronous delivery without a single public user address becomes the primary requirement. | Queues introduce retained ciphertext, availability and deletion policies. A queue acknowledgement is not a Pigeon receipt. Do not put signed plaintext envelopes into a mailbox. |
| [MLS, RFC 9420](https://www.rfc-editor.org/rfc/rfc9420.html) | Larger or asynchronous groups need group key evolution, forward secrecy and post-compromise recovery. | This is group cryptography, not NAT traversal. Plan a reviewed implementation, device credentials, ordered commits, state recovery and an authorized delivery service. MLS epochs alone do not implement owner approval or channel rights. |
| [Signal Double Ratchet](https://signal.org/docs/specifications/doubleratchet/) | Pairwise asynchronous message protection is required independently of the live transport. | A ratchet is neither a relay nor a group protocol. Initial session establishment, bounded skipped keys, transactional state and recovery remain. Do not build a custom hybrid. |

If **send now, receive after everyone disconnects** becomes non-negotiable,
evaluate a maintained encrypted messaging stack with a delivery service.
For existing Matrix users, start with Matrix. For a new account-free design,
compare queued delivery and audited MLS implementations under the same
retention and authorization requirements. Neither is a configuration
switch on the current relay.

## Fast without guessing

- Complete the authenticated handshake before admission or chat. Disable
  early application data: [QUIC/TLS 0-RTT can be replayed](https://www.rfc-editor.org/rfc/rfc9001.html#section-9.2).
  Keep a warm connection and open bounded bidirectional streams rather
  than reconnecting per message. [QUIC streams](https://www.rfc-editor.org/rfc/rfc9000.html#section-2)
  separate ordering, not congestion or application resource limits.
- Validate transport identity, current leases, room, channel, event size
  and signature before persistence. Use [shared ingress budgets](../crates/net/src/ingress.rs)
  across reconnects, plus separate handshake and buffer caps. Cancel slow
  I/O at the deadline. Keep blocking SQLite work and provider activity off
  the network loop. Sleep/wake and network changes require fresh checks.
- After a lost reply, retry identical queued bytes only for the original,
  still-authorized peer. Use capped backoff with jitter and stop at expiry,
  revocation or cancellation. Commit before signing the reply. Never let
  an old receipt delete a different queued frame.
- Keep native secrets out of the webview. Verify the [OS vault](identity.md)
  on macOS and Linux before promising restartable identity. Test device
  sleep, interface changes and app exit on each OS. Do not run a hidden
  background listener solely to improve apparent uptime.

## Acceptance before promotion

Follow the [field procedure](verification.md). Measure cold join, warm
send-to-verified-receipt, local render, and lost-receipt recovery separately.
Use a monotonic clock on the originating device. Report route, sample size,
p50/p95, failures, lost receipts and duplicate commits. Keep retries and
timeouts visible. A round trip to durable storage is not one-way latency.
The [spec targets](../SPEC.md#9-performance-availability-and-quality-targets)
are goals, not observations. Compare routes with the same build, payloads,
devices and workload; collect at least 20 sends per route per host for the
field check and larger runs before interpreting tails.

Block promotion for any unauthorized delivery, duplicate visible row,
false receipt, stale membership accepted after refresh, address disclosure
in relay-only mode or silent fallback. Exercise two and three real hosts,
then ten peers under load. Include denied joins, relay outage, a policy
that blocks UDP, interrupted writes, clock rollback, one slow peer,
repeated reconnects and room expiry. Review observed failures and resource
use, not just latency on successful sends. No protocol guarantees uptime.
