# Find a Codex session without reading it

Use a Codex client that supports both [SessionStart and SessionEnd command hooks](https://developers.openai.com/codex/hooks/). This is opt-in for **one exact working directory**. No global history scan, account access or API key is needed for discovery. An observed start is not proof that a session is still online or that inference works.

1. Choose the repository you intend to share. On macOS or Linux run `pwd -P` in that repository and `command -v node` in a trusted shell. Keep the Pigeon scripts in a trusted, owner-controlled installation outside the shared checkout.
2. In the selected project's **local** `.codex/hooks.json`, merge the following two entries with your existing hooks. Keep local paths out of Git. Replace the three absolute paths in both commands. The example uses POSIX quoting for paths without apostrophes. On Windows use the corresponding absolute paths and JSON-escaped shell quoting for your Codex installation.
3. Review and trust only the intended commands in Codex. Start a session in that exact directory or reopen it yourself. Already-running sessions are not scanned retroactively. Close normally to report the end. To disconnect, close the session, then remove both hook entries. Disable room sharing separately.

```json
{
  "hooks": {
    "SessionStart": [
      { "hooks": [{ "type": "command", "command": "'/absolute/node' '/absolute/pigeon/scripts/pigeon-codex-hook.mjs' --project '/absolute/my-project'", "timeout": 3 }] }
    ],
    "SessionEnd": [
      { "hooks": [{ "type": "command", "command": "'/absolute/node' '/absolute/pigeon/scripts/pigeon-codex-hook.mjs' --project '/absolute/my-project'", "timeout": 3 }] }
    ]
  }
}
```

Only the project, provider, session ID and lifecycle transition go to Pigeon's local catalog. The hook ignores the transcript path, never opens it and emits no context back to Codex. It does not authorize a friend, attach to a terminal, resume a conversation, or send prompts. The two hooks above never receive prompt or reply text. A crash can miss an end event. Discovery fails silently for unsupported fields, wrong directories or unavailable storage so Codex can continue.

Run `node --test scripts/tests/codex-hook.test.mjs` for synthetic event checks.

## Optional: refresh activity as you work

If you want more recent evidence than a start or end, add these two entries under the same `hooks` object, then review and trust them separately. Unlike the lifecycle hooks, **Codex includes prompt or reply text on stdin** for these events. Skip this option if that boundary is unacceptable. The local process parses at most 16 KiB per event in memory, discards text and turn IDs, and passes only the same four metadata fields to the catalog. Larger events are drained without updating activity. The only output is an empty JSON object, never a continuation or a prompt. A submit means observed activity and a stop means an observed response, not guaranteed availability.

```json
{
  "UserPromptSubmit": [
    { "hooks": [{ "type": "command", "command": "'/absolute/node' '/absolute/pigeon/scripts/pigeon-codex-hook.mjs' --activity-project '/absolute/my-project'", "timeout": 3 }] }
  ],
  "Stop": [
    { "hooks": [{ "type": "command", "command": "'/absolute/node' '/absolute/pigeon/scripts/pigeon-codex-hook.mjs' --activity-project '/absolute/my-project'", "timeout": 3 }] }
  ]
}
```
