# Device and network acceptance

**Only the offline step below is implemented here.** A working window,
a second process or two green CI runners cannot satisfy either platform
isolation or communication across independent networks.

## 1. Compare the two locked key formats without a vault or socket

After obtaining the locked dependencies, run these commands from the root:

```sh
cargo test --offline --locked -p pigeon-identity
cargo test --offline --locked --manifest-path spikes/iroh/Cargo.toml --test identity_gate
```

Require the `reopen_v1_record_with_the_public_pin_used_by_iroh` and
`published_transport_vector_matches_iroh_and_signed_membership` tests to
pass. Both use [public RFC 8032 vectors 1 and 2](https://www.rfc-editor.org/rfc/rfc8032.html#section-7.1).
Never use them for a real identity or bind an endpoint with them.

- The [vault fixture](../crates/identity/src/tests.rs) reopens a literal
  version-1 record in memory and checks both keys. Returning the same
  record for another device scope fails even if the backend accepts it.
- The [Iroh fixture](../spikes/iroh/tests/identity_gate.rs) derives the
  same transport public key using the pinned
  [Iroh 1.7.0 key implementation](https://github.com/n0-computer/iroh/blob/21eba9a79aacee3542db5ca2e820c8414e36f26f/iroh-base/src/key.rs).
  A signed lease accepts that device but rejects the event signer as the
  endpoint and rejects an inconsistent owner identity.

This confirms byte compatibility, not a private-key handoff. No backend is
enabled. There is no endpoint binding or keychain access in these tests.

## 2. Require a real isolated platform trial before enabling recovery

Use the [OS-specific acceptance procedure](identity.md#platform-validation-runbook)
in a disposable environment on **each** supported OS. Require independent
processes, one winning create, exact pinned recovery after interruption and
no access by an unrelated test app. Block on prompts, sync, ambiguous
duplicates or fallback. Record pass/fail separately for macOS and Linux.

A future reviewed adapter must hand the transport identity directly to the
native endpoint builder, verify the resulting local public ID against the
pin **before accepting peers**, and never give the webview either seed.
A mismatch stops setup. Test a genuine restart with that same identity
before claiming continuity. Today's disposable room cannot test this.

## 3. Distinguish connectivity from a verified route

The [manual isolated trial](../spikes/iroh/README.md#two-network-evidence-checklist-not-yet-verified)
does not enable native WAN mode. An existing private overlay may establish
that the application works *on that overlay* only. Do not relax its address
checks. A native two-network trial needs a separately reviewed build,
consenting operators, approved networks and an explicitly trusted relay.
No new public endpoint, account or firewall change is part of this check.

For the future trial, use the API from the
[locked 1.7.0 build](../spikes/iroh/Cargo.lock), not a relay availability
indicator:

1. Configure [the builder](https://github.com/n0-computer/iroh/blob/21eba9a79aacee3542db5ca2e820c8414e36f26f/iroh/src/endpoint.rs)
   explicitly. For relay-only, disable direct transports and address lookup
   before binding, supply only the approved relay and TLS trust, and
   verify no direct candidates are advertised. Never silently downgrade.
2. On each authenticated connection, match `remote_id()` against the
   current owner-approved lease. Subscribe to
   [`path_events()` and take a `paths()` snapshot](https://github.com/n0-computer/iroh/blob/21eba9a79aacee3542db5ca2e820c8414e36f26f/iroh/src/endpoint/connection.rs)
   before measurements on **both** sides. Use
   [`is_selected()` and `is_ip()` or `is_relay()`](https://github.com/n0-computer/iroh/blob/21eba9a79aacee3542db5ca2e820c8414e36f26f/iroh/src/socket/remote_map/remote_state/path_watcher.rs).
   An open path is not necessarily the selected path.
3. For each send through its verified receipt, classify mixed paths,
   route transitions or lagged observations separately. A new snapshot
   cannot reconstruct missed events. Do not count uncertain samples toward
   either route's minimum. Any direct path during relay-only blocks the run.
4. Follow the [redacted measurement checklist](verification.md#field-trial-pending-not-run-by-ci).
   Keep direct, relay-only, UDP-unavailable and relay-outage observations
   separate. A timeout must remain visible, not disappear from the results.
   Never log addresses, key material, invitation text or message bodies.

A consistent report is not proof of a field run. Repeat with a third
independent device for the membership and offline recovery gate.
