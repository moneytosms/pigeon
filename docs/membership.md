# Room membership and restart safety

The private SQLite store can keep a signed roster without storing an owner's
private key or a reusable invite. This is a library boundary, not a deployed
identity service. A device still needs its protected signing material, an
authenticated connection and a way to obtain the latest owner state.

## First admission

1. Create the room locally. Verify the **full** owner key over a separate
   channel before accepting any roster. A key inside an untrusted invite
   cannot serve as that check.
2. The owner initializes `Roster::new`. A joining device uses
   `Roster::decode` with its independently pinned room and checks that the
   exact local member ID, signing key and transport key are present. Match
   the authenticated owner endpoint, not a display name.
3. Call `Store::install_roster` before sending anything. The first install
   is a trust decision, not a lookup. It requires an existing, empty room
   with matching expiry. Local preview rooms marked by the daemon cannot
   be promoted. Older populated rooms stay local after schema migration.
4. For a new applicant, the owner's admission guard validates the actual
   peer, challenge, invitation and explicit approval. `Store::admit_once`
   then compares the entire expected snapshot, inserts a replay marker
   (the final 32 signature bytes) and updates membership in one transaction.
   Release the new certificate only after success. A stale approval must
   not be retried against changed membership without review.

## Reading and updating

- The signed snapshot uses the `PGROST1\0` domain, version, room/owner IDs,
  owner key, expiry, epoch, revision, issue time and a bounded count.
  Integers are big-endian; member records contain the transport key and
  fixed-size owner-signed lease in ascending member ID order. The outer
  Ed25519 signature covers every byte before the signature. Only public
  certificates travel in this format. Send snapshots only to authorized
  peers: membership information is itself sensitive.
- The owner is present exactly once. A member ID or key cannot identify
  two people. Adding a member retains existing leases and does not add
  that member to older deliveries. Lease issue timestamps use seconds;
  immutable per-event audience, not timestamps alone, protects queued
  history. Do not add history forwarding without a separate access policy.
- Reconnect requires current owner state. Locally, lower epochs, lower
  revisions, conflicting same-revision snapshots, owner changes and old
  issue times fail closed. An exact reinstallation is idempotent. No
  device can detect an unseen update while partitioned. A signed snapshot
  proves authenticity, not that the owner has not since replaced it.
- A snapshot stops authorizing traffic when its first lease expires, at
  most one hour from issuance. Only the owner can use `owner_roster` to
  recover expired membership and explicitly `renew` before room expiry.
  A local clock earlier than a committed roster update or accepted message
  is rejected. Trusted system time and trusted local storage are required:
  restoring an older database or changing the clock is not prevented.
- Revocation advances the epoch and replaces every surviving certificate.
  Installing the update atomically discards all invalidated deliveries,
  including those to surviving members. Renewal also retires the old queue.
  The daemon must close old connections and cancel pending sends; SQLite
  cannot recall an already transmitted frame. A queue page is not a grant:
  recheck authenticated endpoints and current leases immediately before
  dispatch. Never re-sign or silently retarget old work.
- No encryption at rest or protected key storage is implied here. Room
  purge cascades to invite markers and removes local roster state; it
  cannot erase backups, storage remnants or another person's copy.

## Reproduce

Run `cargo test --locked -p pigeon-store --test membership`. The tests use
temporary databases, synthetic keys, concurrent store handles and a failed
SQLite update to exercise rollback, reopen, replay, renewal and revocation.
They do not establish relay routing, remote propagation or device security.
