# M0 decision: use Iroh for the wire, not for room authorization

Status: experimental, separate Cargo workspace. No app listener or relay service is installed. Do not ship this fixture. It uses disposable signing seeds, synthetic times, and in-memory state. The isolated proof intentionally does not persist anything or represent stream completion as a durable ACK.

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

## Opt-in: one room owner and one guest, two local SQLite stores

On Linux or macOS, run one of these from the repository root. These tests are ignored by default and do not enable a daemon.

```sh
# Automated local fixture with a scripted approval decision
cargo test --locked --manifest-path spikes/iroh/Cargo.toml --test delivery durable_delivery -- --ignored --nocapture

# Interactive fixture: enter approve to continue, anything else declines
cargo test --locked --manifest-path spikes/iroh/Cargo.toml --test delivery manual_review -- --ignored --nocapture
```

[Delivery fixture](tests/delivery.rs): the admission guard checks a signed invitation and a guest proof bound to the authenticated QUIC endpoint. Review alone cannot read a channel. Declining ends the exercise before any database is created. Approval consumes the invitation. The guest durably queues a signed message. The owner commits it, the connection closes before an acknowledgement, and both databases reopen. The same queued frame travels over a second connection. The owner must report a duplicate and retain one copy. Only then does the fixture clear the local queue and reopen it to verify the result.

The identities are synthetic and run inside **one process**. Only the signed message travels over QUIC: invite exchange, key pinning, roster distribution and the acknowledgement decision are local test operations. This does not prove WAN behavior, production replay protection, wire ACK authentication, or recovery of membership after a process crash. Temporary SQLite files are not encrypted and should never contain real data.
