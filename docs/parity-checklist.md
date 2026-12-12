# Platform and provider acceptance

Use this checklist to separate a working preview from a release. A browser
run on three operating systems does not exercise the native windows, and a
native build does not prove chat works between computers.

## Human chat

- For each supported desktop platform, install the exact candidate package in
  a fresh user account. Start normally, opt in to pairing, and complete
  Create, Join, pin verification, approval, two-way messages, and Leave.
  Keep a wrong-pin or declined request separate from the successful one.
- Repeat with the plain terminal and TUI on different devices. If a desktop
  and terminal share the same invitation format, verify that mixed pair in
  both directions. Check multiline entry, Unicode, reconnect behavior, and
  the meaning of any delivery indicator.
- Repeat across two different networks using an approved relay. Verify the
  endpoints did not fall back to a direct path. No personal public host,
  inbound port, or Pigeon provider account is required for this test.
- Disconnect one device with a message pending. Record both sides' visible
  state, then reconnect and check for missing or duplicate messages. Repeat
  with an expired invite and after the host has revoked a guest. Do not infer
  offline or recovery guarantees from an ordinary round trip.
- For Windows, validate WebView2 and storage on the exact installer. Do not
  replace the existing private storage requirement with a permissive path.
  An installed sample is not proof of Windows pairing.

## Provider and consultation

- Start signed out. Verify human chat still works, then use the provider's
  supported sign-in on the owner's own device. Observe only sanitized status;
  a reported login does not authorize Pigeon to run an agent.
- Use disposable synthetic workspaces and a separately consented test account.
  Verify actual containment, including tool permissions, scoped data access,
  egress, and private provider authentication, on the packaged build.
- Inspect the exact candidate snapshot and approve a single request. Cancel
  another, switch room or scope, and verify no late result is shown or shared.
  Keep provider responses distinct from verified worker observations.
- Verify an already-running worker is unchanged, including its session,
  files, and process, after the isolated request. No production adapter may
  run based only on fixture success, a read-only flag, or sign-in status.

Record platform, package hash, revision, and outcomes without room codes,
account details, raw prompts, or message contents. Do not enable unverified
provider or storage paths merely to make this table green.
