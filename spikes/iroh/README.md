# M0 decision: use Iroh for the wire, not for room authorization

Status: experimental, separate Cargo workspace. No app listener or relay service is installed. Do not ship this fixture. It uses disposable signing seeds, synthetic times, and in-memory state. The direct/relay executable intentionally does not persist anything or represent stream completion as a durable ACK. A separate two-process test below exercises signed acknowledgements.

From the repository root:

```sh
cargo test --locked -p pigeon-net
cargo run --locked --manifest-path spikes/iroh/Cargo.toml
```

The initial build needs registry access. The executable takes no addresses, files, or credentials. Use Rust 1.100.1 on Linux. Two new endpoints perform a full handshake per mode. The direct path binds only IPv4 loopback. For forced relay, a disposable HTTPS relay binds on loopback; the clients trust its generated certificate, have no IP transports, and get only this relay address. No public discovery or relay is configured. Neither test is evidence of NAT traversal.

## Evidence

2026-12-12, Linux x86_64, Rust 1.100.1: four consecutive complete runs passed in both modes. A signed fixture reached the correct endpoint. Removing the roster entry or advancing time to expiry denied the same frame. This is a functional check, not a latency benchmark.

1. [Iroh 1.7.0](https://docs.rs/iroh/1.7.0/iroh/) (MIT OR Apache-2.0) provides authenticated encrypted QUIC, including via relays. A relay may observe peer identifiers, timing and traffic volume. This is not anonymity. [Minimal and N0 presets](https://docs.rs/iroh/1.7.0/iroh/endpoint/presets/index.html) differ: do not replace Minimal with N0 without evaluating default infrastructure.
2. [Builder](https://docs.rs/iroh/1.7.0/iroh/endpoint/struct.Builder.html), [Connection](https://docs.rs/iroh/1.7.0/iroh/endpoint/struct.Connection.html) and [relay TLS trust](https://docs.rs/iroh-relay/1.7.0/iroh_relay/tls/struct.CaTlsConfig.html). See [main.rs](src/main.rs) for path assertions, both peer identity checks, and a hard deadline. Waiting for relay connectivity is not proof a particular connection used it. Use observed paths, not preferences, in the UI.
3. [Admission gate](../../crates/net/src/lib.rs) and [regressions](../../crates/net/tests/route.rs). The authenticated endpoint ID comes from TLS. Local trusted state supplies the selected room, channel, owner key, epoch, clock, and both channel-authorized leases. Recheck on each frame, including the sender. Rejection is generic. Only direct human messages are accepted; an authorized endpoint cannot forward another member's frame. One unidirectional stream carries exactly one bounded signed envelope. No zero-RTT, RPC, or arbitrary tool requests.
4. The standalone lock pins Iroh and iroh-relay 1.7.0 and Tokio 1.54.2. Test-only relay dependencies and private signing fixtures stay outside the application workspace. Review dependency licenses, advisories and deployment terms before distribution.

## Promotion gates

- Use two consenting owners on distinct networks, with a separately authorized TLS relay. Test direct-only, relay-only with IP transports disabled, fallback with UDP unavailable, and relay outage. Record endpoint versions, OSes, actual path changes, connection failures and p50/p95 for synthetic traffic. Check no direct candidate leaks in relay-only mode. Verify relay limits and cost with its operator. No third-party relay assumed.
- Reject unapproved and wrong-channel peers, stale epochs, replay and expired leases across reconnects. Before enabling sessions, implement bounded deadlines, concurrent connection/stream and byte quotas, authenticated roster refresh, atomic revocation with stream cancellation and queue purge, and durable ACK/deduplication. Abort on uncertain state. Reissue queued events deliberately after lease replacement, never silently re-sign old messages.
- Test a ten-peer reconnect under loss, shutdown and restart; observe CPU, memory and duplicates. Independently review confidentiality and containment before enabling remote traffic. No production-grade security claim.

## Opt-in: two processes, one machine

On Linux or macOS, from the repository root:

```sh
# Two disposable processes for each decision: approval and refusal.
cargo test --locked --manifest-path spikes/iroh/Cargo.toml --test processes -- --ignored --nocapture

# Interactive: type approve within 30 seconds, or decline by pressing Enter.
cargo test --locked --manifest-path spikes/iroh/Cargo.toml --test delivery manual_review -- --ignored --nocapture
```

The [loopback driver](tests/support/mod.rs) for the [shared exercise](tests/trial/mod.rs) runs a fresh copy of its own test binary as the guest. The guest receives a public owner pin and a short-lived invitation on an anonymous pipe, not through logs or process arguments. This simulates a trusted in-person exchange. It is not a test of how a real user verifies a fingerprint. The guest and owner independently generate signing and transport keys. No production keys or real conversation data are needed.

1. The guest sends its proof over authenticated, direct loopback QUIC. The owner checks the proof against the actual endpoint and requires an approval decision. Refusal invalidates the invitation, leaves owner-only membership intact, and returns a one-byte denial before a guest database exists.
2. On approval the owner commits the spent invite marker and signed roster atomically. Before releasing the roster the fixture reopens the database, checks the committed roster and rejects reusing the invitation. The guest verifies the pinned owner, its own lease and the owner's lease. The fixture uses separate lab protocols for admission and message delivery. It never starts a daemon or provider.
3. The guest queues one signed message in its own SQLite store. The owner admits the transport before reading a bounded frame, commits it and deliberately drops the first reply. The sender must find its delivery still queued after reopening its database.
4. A new connection retries the identical frame. The owner sees a duplicate and sends a signed ACK over QUIC. The guest verifies the ACK against the original frame and current roster, clears exactly that delivery and confirms replay has no effect. The recipient's timeline and search index both contain exactly one row.
5. A second valid message arrives. The owner revokes the guest through a separate SQLite handle after admission but before committing this frame. The stale frame gets no receipt, remains queued on the unaware guest and never appears in the owner’s history. The owner reopens SQLite, confirms the epoch advanced and refuses a stale reconnect before reading another message.

The test is opt-in, bounded to one minute per case and local to one host. Disposable SQLite files are **not encrypted**. No process identity is recovered after a crash. Reopening a database in the same process is not a keychain or device restart test. A receipt is a cooperating peer's signed claim of durable commit, not proof of continued retention or human reading. This does not establish inter-network connectivity, public relay behavior, offline propagation of revocation, or deployment readiness.

### Repeatable recovery measurement

Run `python3 spikes/iroh/measure.py` from the repository root. It builds once, then runs the full approval case 20 times. Each sample starts just before the guest **reconnects** after losing the first ACK and ends as soon as its verified ACK removes the outbox row. That includes the handshake, SQLite reopen, roster checks, retransmission, duplicate handling and signed response. It excludes compilation, admission, the original attempt, the negative tests and shutdown.

The script prints all samples in microseconds and nearest-rank p50/p95 in milliseconds. It fails rather than reporting a partial aggregate. This is the unoptimized Rust test profile on one host, not steady-state chat latency, a direct-vs-relay comparison, or a WAN performance claim.

### Optional, unverified field exercise: two hosts on one isolated LAN

This is a **manual synthetic test**, not a production room or a WAN result. Never run it on a shared, campus or public network. Only use two consenting participants on a private, isolated IPv4 /24 you control. Keep host protections enabled, synchronize clocks and use disposable local accounts and trusted temporary directories. Each participant explicitly opens one short-lived direct UDP endpoint. The test disables public relays, address lookup and router port mapping. It checks the initial source address in addition to the authenticated peer's identity. IP checks are not network isolation. The other device can learn interface details. Stop rather than opening ports, port-forwarding or weakening a firewall.

1. On both machines, first build the manual target and run only its **offline** address and file checks. The network case must be listed as ignored.

   ```sh
   cargo test --locked --manifest-path spikes/iroh/Cargo.toml --features private-lan-trial --test lan
   ```

2. In private interactive terminals, replace the example addresses below with two distinct local RFC 1918 addresses in the same /24. Start the owner first. The owner sees a **public** key pin and the path to a private binary invitation, never the invitation content.

   ```sh
   PIGEON_CONSENT=isolated-synthetic-trial PIGEON_ROLE=owner \
   PIGEON_BIND=192.168.5.4 PIGEON_PEER=192.168.5.7 \
   cargo test --locked --manifest-path spikes/iroh/Cargo.toml --features private-lan-trial \
     --test lan -- --ignored --exact private_pair --nocapture
   ```

3. Transfer that file privately with an existing secure channel. Do not print its contents or put them in a command, issue, log or URL. Use a new user-owned, single-link file with mode 0600 inside a private directory on the guest. Verify the owner's full public pin **independently**. Do not read the pin from the file. The invitation is valid for at most two minutes. On the guest, substitute the trusted pin and absolute file path:

   ```sh
   PIGEON_CONSENT=isolated-synthetic-trial PIGEON_ROLE=guest \
   PIGEON_BIND=192.168.5.7 PIGEON_PEER=192.168.5.4 \
   PIGEON_PIN=FULL_LOWERCASE_PUBLIC_PIN PIGEON_FILE=/absolute/path/to/private-copy \
   cargo test --locked --manifest-path spikes/iroh/Cargo.toml --features private-lan-trial \
     --test lan -- --ignored --exact private_pair --nocapture
   ```

4. After checking the owner's pin, the guest displays its own full public endpoint pin. Send that public pin to the owner through the trusted second channel. The owner has 15 seconds to paste it into the approval prompt. Blank, mismatch or timeout means refusal. Never guess a key.
5. Count success **only** when both terminals report `private_pair ... ok` and one passed test. Record the revision, OSes and pass/fail only. This exercises the same synthetic retry, signed ACK and two revocation checks as the local fixture. No real messages, external workers or relay are involved. The trial has a 180-second timeout; approval can take up to another 15 seconds. Remove the guest's invitation copy after either outcome. The owner file is temporary, but abrupt termination can leave files behind; check both systems. Temporary storage is not encrypted and erasure is not guaranteed.

The ordinary executable, normal tests and loopback CI do not enable this manual target. Only its offline checks and shared loopback flow have been exercised here. A successful private-LAN result cannot establish automatic route fallback or cross-network reachability.

### Negative control: unavailable relay (loopback only)

```sh
cargo test --locked --manifest-path spikes/iroh/Cargo.toml --bin pigeon-iroh-proof \
  stalled_relay_fails_closed -- --ignored --exact --nocapture
```

Require **one passed test**. An ephemeral loopback TCP listener never completes
TLS. Both endpoints have direct IP transports and discovery disabled and only
one configured relay. The test verifies a local connection attempt, rejects
a successful dial or an incoming connection, cancels after two seconds, and
includes shutdown in an eight-second outer limit. This is a test-harness
deadline, not a claim about automatic SDK recovery or delivery after an outage.

### Two-network evidence checklist (not yet verified)

- **Private overlay only:** if two consenting operators already have a private,
  isolated, encrypted /24 linking two machines on independent internet
  connections, they can run the manual field exercise above using only those
  private interfaces. Confirm the route uses the overlay on both machines;
  reject overlapping LAN routes, shared peers, or a public bind. Do not change
  firewall rules, install tunnels, or expose UDP ports to make this work.
  Run the offline guard tests first at the same revision on each host.
- Count success only if both synthetic participants pass, including the
  interrupted delivery, exactly one persisted copy and revocation. Record
  only revision, OSes, path class and outcome. Do not preserve invitation
  data, addresses, pins, logs or packet captures. This can demonstrate
  delivery **over that overlay**, not native NAT traversal or relay fallback.
- **Native WAN:** the current fixture has no such mode. Before running,
  require approved operators and networks, a separately reviewed transport
  harness, an approved relay with explicit TLS trust and metadata policy
  for relay cases, a secure invitation channel and independent pin checks.
  Exercise direct, relay-only, UDP-unavailable and relay-outage cases
  separately. Apply the promotion gates above, verify observed paths on both
  sides and signed durable receipts, and report failures separately. A
  successful handshake alone is insufficient. Never replace the fixture's
  private-address checks or enable default public infrastructure as a shortcut.
