# Browser access: sample, local rooms and future network trials

Opening the static sample in two browsers does **not** connect them. The static UI
uses [demo state](../apps/desktop/src/model.ts), not another user's room.
The [native pairing adapter](../apps/desktop/src/pair.ts) needs an explicit
native window and a Rust command handler. A JavaScript flag is not authority.
Do not expose that handler as a localhost HTTP service or paste real invites
into the sample. Serving the same files over HTTPS does not add messaging. The separate [live-room preview](live-room-preview.md) adds local browser-to-browser WebRTC and encrypted server-hosted rooms. Do not expose its loopback coordinator publicly.

## First live experiment: one browser guest, one native owner

Prefer a separate Rust/Wasm client using the existing [Iroh 1.7.0
pin](../spikes/iroh/Cargo.toml). Its [browser endpoint](https://github.com/n0-computer/iroh/blob/21eba9a79aacee3542db5ca2e820c8414e36f26f/iroh/src/endpoint.rs#L1366-L1379)
has no direct socket addresses. Test an approved WSS [relay client](https://github.com/n0-computer/iroh/blob/21eba9a79aacee3542db5ca2e820c8414e36f26f/iroh-relay/src/client.rs)
carrying peer-encrypted QUIC, not a server that terminates room encryption.
The relay can observe network addresses, endpoint identifiers, sizes and
timing. The web origin supplies executable code and could read plaintext
if compromised. Use a dedicated audited HTTPS origin, no analytics or
third-party scripts, restrictive CSP and an explicit relay allowlist.
Neither a Wasm Iroh browser transport nor a public relay deployment is provided here.

1. Build just the reusable codec, admission checks and transport client
   for Wasm. Exclude SQLite, relay server, native IPC and provider tooling.
   Require matching ALPN and authenticated transport ID, no early writes.
   Reuse the same signed event, lease and [receipt vectors](receipts.md).
2. Give each tab independent ephemeral signing and transport keys. Require
   a new, short-lived relay-compatible invite, separate owner-pin check and
   explicit guest approval. Never accept arbitrary relay URLs or put invites
   in URLs or logs. Do not reinterpret a loopback invite as remote access.
3. Start with memory-only chat. A tab receiving text is **not** a durable
   delivery. Negotiate distinct session-only semantics before exchanging
   messages; do not emit a durable ACK, silently clear a durable outbox, or
   downgrade an existing room. Reload means a new guest. For persistence,
   separately design key custody, eviction, multi-tab ownership and crash
   recovery. [IndexedDB](https://www.w3.org/TR/IndexedDB-3/#transaction-durability-hint)
   durability is a hint, not an OS vault or a retention guarantee.

[WebRTC data channels](https://www.rfc-editor.org/rfc/rfc8831.html)
are the alternative if direct browser paths justify a second native stack,
authenticated signaling, ICE candidate privacy controls and
[TURN](https://www.rfc-editor.org/rfc/rfc8656.html) fallback.
[WebTransport](https://www.w3.org/TR/webtransport/) connects to a server,
not an arbitrary Iroh peer. It would require additional infrastructure
and separate end-to-end protection beyond the server connection.

## Evidence required before showing “live”

- Verify a production static build in clean Chromium, Firefox and WebKit:
  sample messages stay in one tab; no native commands, pairing, relay or
  provider requests. Never count two demo tabs as a peer trial.
- With separate authorization, use two controlled networks and synthetic
  text. Check both directions, relay-only path evidence, wrong pins, stale
  invites, denial, duplicate delivery, lease expiry, revocation, offline
  relay, tab suspension and reload. No plaintext fallback. A browser
  [WebSocket error](https://github.com/n0-computer/iroh/blob/21eba9a79aacee3542db5ca2e820c8414e36f26f/iroh/src/endpoint.rs#L2071-L2073)
  alone cannot identify an HTTP rejection reason.
- Record browser versions, build hashes, observed paths, cold join and warm
  delivery times separately. Follow the [field gate](device-field-gate.md)
  for redaction. A browser-to-native pass says nothing about browser-only
  hosting, background delivery, or browser-to-browser connectivity.
