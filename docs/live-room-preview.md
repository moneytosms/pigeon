# Browser-hosted and server-hosted rooms

Run the experimental browser app from the repository root:

```sh
pnpm install --frozen-lockfile --ignore-scripts
pnpm room:live
```

Open the address printed by the service. Use synthetic messages and separate
browser profiles for a local trial. The server binds to loopback only. The
existing `pnpm web` command still opens a disconnected sample. These modes
do not use the Tauri bridge, terminal chat or providers.

| Mode | What runs after the owner leaves | What the server handles |
| --- | --- | --- |
| Browser-hosted | The owner's tab needs to stay reachable. If it leaves or its lease expires, the room ends. | Join requests and encrypted connection setup. Actual messages use a WebRTC data channel. |
| Server-hosted | Previously approved members can keep chatting while the service runs and they stay connected. New guests still need approval. | Join requests and a bounded in-memory queue of encrypted messages. The server does not keep plaintext chat history. |

Create a room, copy a fresh one-time invite link or code privately, and compare identity
pins independently before approving. Keep invite content out of logs and
public channels. Invites expire after two minutes, not the conversation. There is no fixed
session length. Ending a room cannot erase a recipient's
copies or screenshots. Server-hosted here does not mean offline persistence,
automatic recovery after restarting the service, or a public service.

## If a Tab room stalls after approval

A verified pin allows the join; it does not establish a WebRTC data channel. If you can finish approval but the composer never appears, try **Server room** in both profiles with a fresh invitation. This tests the mailbox path without requiring a direct channel. It does not prove WebRTC works. Keep the loopback service private; do not open a port or disable browser protections.

## Verify before wider use

The loopback service and local peer tests are separate from a cross-network
trial. A browser may exchange private address information with an approved
peer when attempting a direct connection. The preview does not configure a
public STUN or TURN server. Do not assume direct connections work across
networks that block peer traffic.

HTTPS deployment, a reviewed origin and relay policy, key recovery and
separate-device testing are still required before treating the preview as a
shared service. See [security boundaries](live-security.md) and
[browser transport options](browser-transport.md).
