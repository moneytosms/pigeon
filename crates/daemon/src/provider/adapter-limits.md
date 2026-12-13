# OpenCode and Antigravity: what the checks prove

Both adapters are **approval-only**. Pigeon must have a local owner's authorization
before asking. A successful login probe is not a security check. A rejected tool
policy cannot be overridden by approving a message.

Only Pigeon opens the chosen source tree. It sends bounded project excerpts and
a question to a fresh CLI process in a private scratch directory. A session
query sends only the question, activity state and timestamp. It cannot explain
a private transcript, and never resumes, exports, or writes to a selected session.
The vendor may retain the **new** review under its own login. The installed CLI,
its permission engine and the account owner remain trusted; this is not an OS
sandbox. Neither provider is suitable for unattended room replies.

## OpenCode

- The [CLI](https://opencode.ai/docs/cli/) owns sign-in. Pigeon recognizes OAuth
  inventory, not token validity. Empty inventory is signed out. Unrecognized
  output or API-key-only inventory is unknown. A review requires one unambiguous
  supported OAuth backend, restricted via `enabled_providers`; it must not fall
  back to an unrelated free model.
- The adapter uses the v1 [permission dialect](https://opencode.ai/docs/permissions/)
  in scratch with `--pure`, sharing off, every tool denied and a preflight of the
  effective agent. Unsupported configurations, custom extensions, unknown policy
  shapes, tool events and incomplete output fail closed. No downgrade is suggested.
- [Session list](https://github.com/anomalyco/opencode/blob/v1.19.6/packages/opencode/src/cli/cmd/session.ts)
  reports metadata, not liveness. Exact-project matches among the latest 100 rows
  are **recent**. No title, raw ID, transcript, background HTTP server or inferred
  running status. Running detection remains unverified.

## Antigravity

- Uses `agy login --status` on supporting versions, then
  [ACP](https://antigravity.google/docs/cli/acp/) over stdio. Client file and
  terminal capabilities are off; no MCP servers, tool approvals or callbacks.
  The vendor can have built-in tools even with no client capabilities. A review
  therefore requires existing [permission rules](https://antigravity.google/docs/permissions/)
  explicitly denying commands, file reads and writes, URL reads and execution,
  and MCP, with no detected hooks or extensions. Default settings may not meet
  this bar. Pigeon never changes those settings. Do not disable tools for all your
  other sessions just to use Pigeon.
- Uses ACP session listing when advertised. A session is **running** only if an
  exact directory and UUID also match an active row in the
  [conversation listing](https://antigravity.google/docs/cli/conversations/).
  Other matches are recent. Unsupported ACP listing is reported as unavailable.

## Checks

Run `cargo test -p pigeon-daemon -- provider::` on Unix with Python 3. The offline
subprocess test replaces both CLIs in a private home. It asks to change a source
file and read a file outside the project, with symlink and hardlink aliases. The
test checks that the prompt never contains the outside marker, the files remain
unchanged, only a fresh turn is started, and an unknown session is rejected.
The doubles test Pigeon's contract, not the behavior of a signed-in vendor.

A separate Linux smoke check used the OpenCode 1.19.6 binary and an empty home:
installed, signed out, no sessions. The tools-off debug probe showed all tools
disabled; restricting the provider to an absent account failed as expected.
Antigravity was not installed. **No authenticated live turn was tested.** Before
marking either adapter complete, repeat the above with a disposable, signed-in
local project, compare session state and history before and after, and confirm
an outside-file request returns no contents and the working tree is unchanged.
