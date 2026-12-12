# Device-hosted browser rooms

The person who starts the room keeps its keys and approves guests in their
browser. Everyone makes outbound requests to a shared relay. No participant
has to publish their computer, run a server or own a domain.

This is a development preview, not a deployed chat service.
The app distributor supplies static files. A separate operator supplies the
relay. The local exercise below runs both roles on one computer to test
their separation. No public endpoint ships with Pigeon.

## Chat without an agent

You can select **Human-only room** before creating a named relay room. The
room’s signed policy prevents all Pigeon requests and replies, including
from guests with a companion. Plain text that happens to contain an
`@mention` remains plain text. The policy cannot change once created.

For a separate, strictly human-only local service run `pnpm room:human`.
Choose **Tab room** for a two-person direct channel that ends when the
host disconnects, or **Server room** for a group that can stay after the
owner leaves. In the latter, the service must be running and at least one
approved guest must keep polling. **End room** closes it for everyone.
Neither mode loads agent routes. [Local setup and limits](live-room-preview.md).

No provider, agent login, companion process or API key is required to talk
to people. The static browser build below cannot run a local provider.
Choose a display name, create a room and pass the one-time invitation
privately. Check identity pins: a familiar display name alone does not
authenticate your friend.

On a companion-enabled build, **Human chat only on this device** keeps
your own agent out of the conversation. **Pause pigeon** stops new local
requests without ending the room. These device controls are not a promise
about what someone else does with a message after receiving it.

## Try it on one computer

Use Node.js 24 and pnpm 11.25.0. From the repository root in terminal 1:

```sh
pnpm install --frozen-lockfile --ignore-scripts
node scripts/relay-server.mjs --app-origin http://127.0.0.1:4317 --port 4318
```

In terminal 2, also from the repository root (POSIX shell, Python 3):

```sh
VITE_PIGEON_RELAY_ORIGIN=http://127.0.0.1:4318 pnpm build:relay
python3 -m http.server 4317 --bind 127.0.0.1 --directory apps/desktop/dist-relay
```

Open **http://127.0.0.1:4317/** in two separate browser profiles. Keep the
addresses exact: the relay accepts only the configured app origin and the
static build selects the relay, not the invite. Do not substitute localhost,
serve the repository root or expose these test ports. A loopback invite
cannot reach another device. Use synthetic data.

1. In the first profile choose **Create a room**. Copy the invite link or
   reveal the code and pass it privately to the second profile. Invitations
   are single use and expire within two minutes.
2. In the second profile, open the link or choose **Join a room** and enter
   the code. Select **Request to join**. Opening a link alone should not
   admit a guest.
3. Exchange the **full** pins through a different trusted channel, such as
   a call with the person you invited. The guest enters the host's pin
   and chooses **Verify host**. The host enters the guest's pin and chooses
   **Approve guest**. Decline if either identity is uncertain.
4. Send a message in each direction. Shift+Enter adds a line. Enter sends.
   Relay acceptance does not mean the other person saw the message.
5. As the host, end the room and confirm. Check that the other profile
   cannot keep sending. Stop both local processes with Ctrl+C.

For a repeatable browser run with a local Chrome or Chromium executable:

```sh
CHROMIUM=/path/to/chrome node apps/desktop/tests/relay-e2e.mjs
```

This exercise uses separate local origins, not independent networks.
The [older local previews](live-room-preview.md) are separate builds:
their WebRTC and server-room behavior does not configure this relay.

## What the relay can see

Each guest exchanges encrypted messages with the host using Web Crypto.
The host signs admissions, reads guest messages, and forwards them encrypted
for each other approved guest. Guests never send directly to each other.
The relay keeps temporary routing state and
bounded ciphertext queues in memory. It sees public keys, room and member
identifiers, join requests, routing, sizes and timing. The operator can see
client IP addresses and can delay, drop or deny traffic. Confidentiality
depends on trusted app code and devices: a compromised app origin can serve
code that reads messages or secrets before encryption.

Treat the entire invite as a secret. Keep it out of screenshots, issue
reports, analytics and logs. Ending a room cannot remove copies, clipboard
history or screenshots held by others. There is no offline mailbox, durable
delivery receipt or room recovery after a restart.

Keep the host tab awake. Closing it, losing connectivity or browser sleep
ends forwarding. Guests independently require a fresh encrypted response
from the host and close their chat after the 20-second client lease lapses.
There is no fixed session duration. End the room when you are done.
The relay drops the room after 30 seconds without a valid host poll.
Single-use invites rotate every two minutes while awaiting a new guest;
this does not disconnect approved members. A room supports ten people
including the host. After 127 guest admissions (including rejected requests),
existing participants can continue but new guests need a fresh room.
Start a fresh room with fresh invites if access is lost.

Upgrade the app and relay together. The relay uses `expires: 0` as a stable
value bound into signatures and encryption, not a renewable wall-clock date.
The app rejects a mismatched relay rather than silently accepting an old cap.
Local preview modes also rely on renewable leases, not a session timer.

## Before any cross-network trial

- Use separate trusted HTTPS origins for the static build and the relay.
  Set `VITE_PIGEON_RELAY_ORIGIN` when building and `--app-origin` when
  launching the relay. Use exact origins without a path, trailing slash,
  query or fragment. These are public configuration values, not secrets.
- Use a dedicated static app origin without unrelated apps, service workers,
  analytics, or third-party scripts. Send `Content-Security-Policy` with
  `frame-ancestors 'none'` as an HTTP response header to block embedding.
  The local Python server does not set this protection.
- The relay process binds only to loopback. An operator's TLS gateway must
  validate the public host and app origin, forward only the required API
  routes, preserve Origin and Authorization, and set upstream Host to
  `127.0.0.1:<relayPort>`. Disable redirects, cookies, caching, body and
  credential logs. Apply rate and request limits at the gateway. Browser
  origin checks are not a replacement for authentication or abuse controls.
- Use two consenting devices on different networks with an approved relay.
  Repeat the flow, then test abrupt host loss and stale invites. Record only
  outcomes, versions and elapsed times, not raw traces. Until that trial,
  do not infer WAN reachability or production readiness from local tests.
