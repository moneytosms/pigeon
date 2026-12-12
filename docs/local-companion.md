# Answer a teammate with your own Pigeon

The **recipient** runs the companion. Asking a teammate a question does not
give you a session on their machine. Each person who wants to generate replies
runs their own copy. Plain chat participants don't need a provider.

### Local two-profile exercise

Use a trusted checkout and a private terminal. This example runs both browser
profiles on **one computer**. It does not publish your machine or test Internet
delivery. Use fictional questions. For a relay on a different machine, see
[the relay guide](browser-relay.md) and pin its exact HTTPS origin at build time.
Do not proxy the companion or open its port to your network.

1. Install Node 24 and pnpm 11.25.0. From the repository root, prepare the
   relay UI and start the relay in terminal one (POSIX shell):

   ```sh
   pnpm install --frozen-lockfile --ignore-scripts
   VITE_PIGEON_COMPANION=1 VITE_PIGEON_RELAY_ORIGIN=http://127.0.0.1:4318 pnpm build:relay
   node scripts/relay-server.mjs --app-origin http://127.0.0.1:4317 --port 4318
   ```

2. On the recipient's machine, [configure a dedicated Codex login](codex-representative.md).
   Use a trusted, supported native Codex
   executable, not a package manager shim. Replace the absolute path below.
   Start the companion in terminal two:

   ```sh
   node scripts/pigeon-bridge.mjs --port 4317 --codex /absolute/path/to/codex
   ```

3. Open **http://127.0.0.1:4317/** in both profiles. Create a room, join
   and verify the peer pins as in the relay guide. Direct a question to
   the other person's Pigeon. The recipient should read the entire question
   before entering the private activation code in the **Activation code**
   field and choosing **Prepare draft**. This step sends the question to
   their configured provider and can use their account allowance. Never put
   the activation code in an invite, room message, URL or screenshot.
4. For a status question, optionally enter owner-approved test totals from
   your [private evidence preflight](project-evidence.md) before preparing.
   Check the private draft for mistakes or private details. Sending is
   a separate action and makes the reply visible to the room. Discard an
   unsafe draft. Stopping a request can't undo data already sent to a
   provider. Stop the companion with Ctrl+C. Restart to rotate the code,
   change executables or reload rebuilt static files.

### Pair with teammates on separate devices

Every participant in this companion route uses the same exact private app
origin on their own device, such as `http://127.0.0.1:4317`. Configure the
relay once to accept that exact origin, and build every participant's copy
with the same independently approved **HTTPS relay origin**. The outbound
relay carries ciphertext; the loopback companion isn't publicly reachable.
Invite links are interpreted by each participant's own local copy.

The HTTPS relay deployment and its operator are not part of the application
or its Pages site. The relay needs network reachability, but participants do
not configure inbound ports or publish their machines. This route still
needs a verified independent-network run before release. Use freshly chosen,
trusted browser profiles; don't reuse an origin where unrelated apps or
service workers are installed.

A participant without a provider may serve the same companion-enabled
bundle at that private loopback origin with a local static server, and select
**Human chat only on this device**. It has no local draft endpoint, no
activation code, and makes no inference request. For a separate no-agent
room, run `pnpm room:human` instead.

### Permissions and background replies

See [Pigeon permissions](pigeon-permissions.md) for scoped session discovery,
background status, editable grants and the optional Codex read tools.

### Scope and checks

The bridge accepts one draft at a time, at most ten starts per minute. Its
90-second timeout applies to **one draft**, not the room. It accepts a
question of up to 1,000 UTF-8 bytes. The API supports optional owner-approved
integer test counts only. It does not ingest files, commands, tools, room
history or provider credentials from the browser. The companion does not
have a send API. A local process with the code can imitate browser approval:
keep the device, trusted build and terminal private. Do not use this on a
shared or untrusted computer.

Run `node --test scripts/tests/pigeon-bridge.test.mjs` to exercise a real
loopback listener with an injected test provider. This does not check a
live sign-in or consume provider usage.
