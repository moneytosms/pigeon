# Browser room safety and evidence

Use **fictional messages on one trusted computer**. These are temporary,
human-only browser experiments, not a public chat service or a substitute
for the native membership protocol. A successful two-tab test does not prove
that two devices, other networks, different browsers, or a proxy will work.
Do not expose the local service, tunnel its port or point it at a real room.

## Before connecting

1. Start the reviewed local build yourself. Open `http://127.0.0.1:4317/`
   without a query. The static browser sample and Tauri preview are separate builds.
   A local invite link can prefill the join form, but cannot join on its own.
   It carries a secret in its fragment, which the app removes on load.
   Open only an expected local invite and confirm both pins separately. A loopback origin does not
   authenticate which local process is serving the JavaScript.
2. Use a fresh private test profile, with no untrusted extensions, injected
   scripts, cached service workers or real accounts. The page can see all
   plaintext and browser-side keys. A modified client, compromised computer
   or malicious asset server defeats application-layer encryption.
3. Exchange the invite privately, as text or a local link. Compare **both full pins** directly
   in the original windows or over an independent trusted channel. A pin
   delivered with the code, or reported solely by the room service, is not
   independent evidence. Reject an unexpected request. If the code leaks,
   end that room and create another. Do not submit codes, pins, addresses,
   traffic captures, screenshots containing messages or request headers in
   bug reports.
4. Close the experiment, stop the service and clear any clipboard history
   you used. Closing cannot erase a recipient's copy. JavaScript memory,
   browser caches, process dumps and OS swap are not secure deletion.

## Admission and limits

The [local service](../scripts/live-server.mjs) checks the exact loopback
Host and Origin on JSON API requests and does not grant cross-origin access.
This protects a browser boundary, **not** other processes on the computer.
Creating a room needs no account. Joining consumes a single-use code, not an
approval. Subsequent requests use a separate random bearer token scoped to
one room member. Keep it private. Do not run a proxy that records headers.

| Service limit | What happens |
| --- | --- |
| 8 concurrent rooms | No fixed duration. A detached server room closes when the last approved guest leaves or stops polling. Service restart drops all rooms. |
| 2 people in a tab room; 10 in a server room, including owner | Pending slots count. Up to 128 admissions over a room's life. |
| 120 seconds for an invite or pending approval | Rotating a code supersedes the old one. Unapproved requests time out. |
| 30 seconds without an owner heartbeat | Tab room closes. Server room detaches the owner and rejects new joins until the owner returns. |
| 120 seconds without an approved guest poll | Guest loses access. An old token is not a way back in. |
| 64 boxes or 1 MiB of encoded boxes per recipient | Oldest queued boxes are discarded. A poll returns at most 16 at once. |

A **passive** server-owner timeout permits the original live tab to reattach
by polling while the room remains valid. A successfully processed **explicit
leave** invalidates its bearer token. The difference matters when a browser
suspends a tab or drops a request on unload.

## Two different boundaries

**Tab room.** The local API coordinates two tabs. A separately checked
SHA-256 fingerprint binds the remote WebRTC description to the expected
DTLS certificate. The invite secret protects the signaling content; knowing it
is not evidence of who owns a certificate. Text travels over the ordered
data channel. A receipt means the other tab accepted a message in memory,
not that a person read it or that a database stored it.

The local HTTP listener and the WebRTC path are different. No configured
STUN or TURN server does **not** mean that ICE stays on loopback. Browsers can
gather network information and perform connectivity checks. The peer may
learn addressing or interface information. Use only authorized test peers
and networks. See [WebRTC security architecture](https://www.rfc-editor.org/rfc/rfc8827.html)
and [IP address handling](https://www.rfc-editor.org/rfc/rfc8828.html).

**Server room.** The coordinator holds bounded opaque envelopes in RAM and
routes them to individual recipients. A successful send indicates service
acceptance, not delivery. A disconnected tab can miss messages. Do not rely
on ordered, gapless history, recovery after reload, or delayed delivery.
Only already approved guests should continue after the host leaves.
Leaving is not the same as ending the room. If an end request cannot reach
the service, do not assume the other tabs have stopped.

In the [server-room client](../apps/desktop/src/hosted.ts), a pin covers
both ephemeral P-256 public keys. The host signs an admission binding the
guest's public keys and member ID to the room, owner and the fixed session marker. That is
**not** a signature on every chat message. Each sender and recipient derive
directional keys from ECDH and HKDF-SHA-256, using a secret salt carried in
the invite. The salt alone is not a decryption key. The
[envelope helpers](../apps/desktop/src/room-api.ts) use AES-GCM with a
fresh random 96-bit IV and 128-bit tag. Associated data binds the protocol,
room, owner, session marker, sender and recipient. The receiving tab compares an
authenticated counter with the sender's high-water mark; the service's
queue cursor alone does not establish freshness.

Do not treat these keys as permanent identities, or the conversation as
a transferable proof of authorship. There is no ratchet or post-compromise
recovery. Removing someone cannot revoke a key or data they have copied.
Start a fresh room and recheck pins after any suspected disclosure.

**Visible to the service:** room and membership identifiers, public keys,
approval decisions, timestamps, routing, packet sizes, invitation redemption
and bearer authorization. In particular, the server can withhold, delay,
reorder or drop traffic. Encryption alone does not prevent these failures,
hide traffic patterns, or prove freshness. A client must also check identity,
recipient, room, lifetime and replay state. See [AEAD and nonces](https://www.rfc-editor.org/rfc/rfc5116.html#section-3.1).

## Regression checklist

These are requirements to verify, not a claim that all platforms passed.
Use isolated profiles, generated credentials and synthetic messages. Never
record raw request/response bodies, tokens or SDP as evidence.

- **Entry points:** production static sample contains no live or native
  startup path. The live page refuses URL credentials, frames and a different
  origin. Asset requests stay on the reviewed origin. API calls use fixed
  JSON POST routes, no cookies, redirects or cross-origin grants. Wrong Host,
  Origin, method, media type or authorization cannot change state.
- **Admission:** wrong or mismatched mode, missing owner, unknown key, stale
  code, repeated redemption, wrong pin and declined requests fail closed.
  Pending guests cannot read or send messages. Owners cannot approve
  themselves. Switching to a new identity requires fresh approval.
- **Integrity:** malformed, oversized, duplicate or wrongly addressed packets
  never appear as genuine text. Changing the ciphertext, recipient, room,
  author, approval or session marker invalidates the affected message. Replaying
  valid contents under a fresh queue number must not duplicate display.
- **Lifecycle:** test explicit leave versus end, a failed end request, tab
  suspension, host crash, backwards clock changes, idle expiry, lease
  expiry during a pending operation, and a page restored from history.
  Stale asynchronous work must not repopulate a closed room. Verify that
  one tab cannot renew another's lease.
- **Limits:** independently exercise body size, member count, pending slots,
  queue eviction, room count, request deadlines and rate budgets. A full or
  expired room must not silently fall back to another transport or plaintext.

For any future nonlocal experiment, separately review authentic asset
delivery, TLS, endpoint authentication, signaling consent, network policy,
abuse controls, revocation, key rotation and retention. Use the
[device field gate](device-field-gate.md) for evidence handling.
