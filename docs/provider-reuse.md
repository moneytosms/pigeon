# Provider setup without credential sharing

In the desktop demo, open **Settings → My pigeon → Provider setup guide**.
Pick a CLI to see instructions. This is a help panel, not an account connection.
You can skip it entirely. The selection disappears when Settings closes.
No installation, detection, subprocess, session import or network request is part
of this guide. Pigeon does not see the result or change its paused state.

If you already use a trusted vendor CLI, you can check it independently in your
own terminal. Keep the output private: it may identify your account or workspace.

| Tool | Optional check outside Pigeon | Why the adapter stays off |
| --- | --- | --- |
| [Codex](https://developers.openai.com/codex/auth/) | `codex login status` | Login does not demonstrate allowed workspace access, tool restrictions or isolation. |
| [Claude Code](https://code.claude.com/docs/en/cli-reference) | `claude auth status --text` | A personal login is not authorization for Pigeon to use a subscription on your behalf. |
| [Antigravity](https://antigravity.google/docs/changelog/) | `agy login --status` (1.5.28+) | The status code says nothing about tool restrictions. |
| [OpenCode](https://opencode.ai/docs/cli/commands/) | `opencode auth list` | A saved account is not evidence of an active session. |
| Other ACP agents | None | No reviewed adapter or capability contract. |

For personal use, the vendors handle sign-in in their own tools via
`codex login`, `claude auth login`, `agy login` or OpenCode’s account manager. Do not paste tokens, keys or CLI output into
Pigeon. There is no API-key fallback.

## What we learned from existing tools

Source review, 2026-12-12. These are design references, not dependencies.

- **T3 Code** separates [provider instances and capabilities](https://github.com/pingdotgg/t3code/blob/bf03d61ac9edca612eec2edef1a6bb3bfa4b8e3a/docs/internals/03_providers.md)
  from [onboarding state](https://github.com/pingdotgg/t3code/blob/bf03d61ac9edca612eec2edef1a6bb3bfa4b8e3a/apps/web/src/onboarding/providerReadiness.logic.ts).
  Distinguish missing, signed out, unknown and disabled. A binary on disk cannot
  prove an account or permissions. Do not inherit a local shell or its shims.
- **Orca** separates [agent discovery](https://github.com/stablyai/orca/blob/4caf15bee4b55f7ba834a5d9867f15f1771f5af3/src/renderer/src/components/settings/agents/launch/AgentDetectionCatalog.tsx)
  from [launch availability](https://github.com/stablyai/orca/blob/4caf15bee4b55f7ba834a5d9867f15f1771f5af3/src/main/runtime/agent-session/launch/structured-agent-availability.ts).
  Recheck stale results before use. Its [permission defaults](https://github.com/stablyai/orca/blob/4caf15bee4b55f7ba834a5d9867f15f1771f5af3/docs/site/content/docs/agents/supported.mdx)
  are inappropriate for untrusted messages. A worktree is not a sandbox.
  No permission bypass, custom launch commands or terminal bridge.

[T3 Code's MIT license](https://github.com/pingdotgg/t3code/blob/bf03d61ac9edca612eec2edef1a6bb3bfa4b8e3a/LICENSE)
(2026 T3 Tools Inc.) and [Orca's MIT license](https://github.com/stablyai/orca/blob/4caf15bee4b55f7ba834a5d9867f15f1771f5af3/LICENSE)
(2026 Lovecast Inc.) require preserving their copyright and permission
notices in copies or substantial portions. No upstream code or assets were
copied. Before importing any in future, review the exact revision, file and
dependency licenses, include applicable notices, and separately check branding
and vendor permissions. Neither repository license grants provider account access.

## Before enabling anything

1. Establish a supported account and integration path for that vendor and
   workspace. [Codex app-server](https://developers.openai.com/codex/app-server/)
   documents stdio and account/read with refreshToken false. That is a candidate
   for review, not an implementation. Do not forward raw account details to
   the UI, peers or logs. No listening port is needed for a local stdio design.
2. Check [Anthropic's integration terms](https://code.claude.com/docs/en/legal-and-compliance)
   separately. Owner operation of an unmodified CLI differs from offering a
   Claude.ai login or routing requests on someone else's subscription.
   [Bare mode](https://code.claude.com/docs/en/headless) does not reuse a
   subscription login. If no compliant path meets Pigeon's constraints, stay off.
3. Require [platform-specific isolation evidence and fresh local approval](providers.md).
   Verify the exact executable, version, permissions and allowed context again
   before each use. Unknown capabilities, inherited tools or remote triggers
   must never grant authority.

## Offline UI check

Run `pnpm build`, then `CHROMIUM=/path/to/chromium node apps/desktop/tests/provider-guide-smoke.mjs`
from the repository root. The check serves built assets by interception, rejects
unexpected requests and uses only synthetic drafts and snapshot data.
