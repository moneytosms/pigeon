# Signed human-message receipts (v1)

The protocol below describes the store transaction. Its lifetime depends on the backing store. The desktop code-pair path commits to memory; a terminal session uses a temporary database. Neither promises restart recovery. Browser rooms use a separate protocol. See the [illustrated routes](architecture.md).

A receipt is a signed assertion that **one peer committed one exact message**.
It does not mean a human saw it. A malicious peer can lie about persistence.
There is no group quorum or guaranteed delivery after a lease expires.

1. Queue the event and intended members together with `Store::enqueue`. Use
   `Store::pending` and recheck permission via the authenticated link before
   each send. The sender retains the frame across disconnects.
2. On the receiving end call `Store::receive_and_ack` with the link from the
   transport handshake, one bounded frame, the local member's signing key and
   local time. The store checks the installed owner-signed roster, signatures,
   direction and channel. Only a successful SQLite commit (or an exact
   duplicate) yields bytes to return. No receipt on a failed write.
3. Bound the response read by `pigeon_net::ACK_LEN`. Pass that response and
   the **original outgoing bytes** to `Store::apply_ack`. It rechecks fresh
   state and verifies the expected recipient's signature in the same write
   transaction that clears that recipient's exact pending row. A valid replay
   returns `Ok(false)` and does not change another delivery. A stream close,
   timeout or invalid response never marks a message delivered.

The ACK is 257 bytes, in order: ASCII `PGACK01` plus NUL (8), protocol version
(1), room/channel/event/author/recipient IDs (16 each), big-endian membership
epoch (8), sender and recipient transport keys (32 each), SHA-256 of the full
signed message frame (32), SHA-256 of the signed recipient lease (32), Ed25519
signature over all preceding bytes (64). The verifier reconstructs the prefix
locally; no field of the reply is authoritative. The sender frame already binds
its own signed lease. No receipt timestamps or free-form text are accepted.

This path requires a current roster on both sides, even in tests. Treat a
membership change as a reason to cancel old streams. Do not forward or send
old messages to newly added peers. This is a one-message protocol, not a
history sharing or catch-up service.

Run `cargo test --locked -p pigeon-store --test receipts` on Unix. These tests
use independent SQLite stores and no network, real accounts or credentials.
