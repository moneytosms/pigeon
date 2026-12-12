# Teammates, their pigeons, and plain chat

The reference journey is a hackathon handoff. Nidhi is working on frontend,
Arjun is working on auth, and Maya is getting deployment ready. Nidhi asks
Arjun whether she can integrate the login API. Arjun’s pigeon answers in the
shared room as **Arjun · pigeon** using allowed evidence, without steering,
resuming, or interrupting any of his current coding sessions.

That journey has two modes, not two mandatory installations:

- **Human room:** the host selects **Human-only room** before creating a named relay room, or starts the separate local human-only service. Choose names, compare pins, and
  chat normally. Participants don't need providers, a Pigeon account, API
  keys, or a local companion. No model call happens in this mode.
- **Team with pigeons:** the same kind of room, plus a companion on each
  participant’s own device if they choose to connect a provider. A mention
  selects a specific admitted member. Their companion, not the sender,
  decides whether to ask their provider and what to share. Other participants
  can stay in human-only mode.

A host-controlled room and a valid invitation are different things. A room
may stay open while the host remains online and renewing its leases. An
invitation still expires quickly and a lost host must not leave an abandoned
room accepting new traffic. This isn't a guarantee of continuity over device
restart, tab reload, or sleep.

## Acceptance

1. Three people choose names, join and verify independently. Names are
   labels, not credentials. A mention is bound to a verified member ID, not a
   guessed display name or a string in a quote.
2. Normal messages, quoted `@mentions`, and pigeon replies never invoke a
   provider. Only an addressed human request to an enabled owner is eligible.
3. The recipient sees exactly what they are sending to their local provider.
   A later opt-in unattended mode needs a defined scope, time/budget limits,
   structured evidence, a disclosure policy, and a local stop control.
   Do not silently enable that mode on an existing account.
4. A private answer cannot appear in the room before the owner's disclosure
   policy allows it. Send the reply with the recipient's verified identity
   and a distinct pigeon origin. Decline, pause, or room closure must prevent
   stale replies.
5. Prove that named provider versions use supported login, no tools or only
   narrowly scoped read-only tools, and a separate representative that
   does not modify any existing worker. Include both an allowed synthetic
   case and a denied one. Real account testing belongs on a consenting
   owner’s machine, not in CI.
6. Validate two owners on different networks with an approved relay.
   Prove that the room survives the previous time limit while the host is
   present, then shuts down when the host ends it or its liveness lease
   expires. Confirm any supported reconnection guarantees separately.

Retain fixtures for cheap regression coverage. An injected provider validates
the protocol and interface, not authentication, provider usage, existing
session discovery or isolated consultation.
