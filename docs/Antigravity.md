# Antigravity: connect a project without sharing the session

Run `agy` and sign in through Google's own UI. On [CLI 1.5.28 or later](https://antigravity.google/docs/changelog/), `agy login --status` checks sign-in locally (exit 0 for signed in, 1 otherwise). Older versions may not recognize this command. In the **trusted local project** you want Pigeon to notice, merge this entry into `.agents/hooks.json`. Replace the three example paths with the absolute paths to your trusted Node installation, your copy of Pigeon, and the canonical project root. Use local directories without shell metacharacters. Keep this configuration local, not in a shared commit. Do not overwrite existing hooks.

```json
{
  "pigeon-presence": {
    "SessionStart": [{"type":"command","command":"\"/usr/bin/node\" \"/opt/pigeon/scripts/pigeon-agy-hook.mjs\" \"/work/project\"","timeout":3}],
    "PreInvocation": [{"type":"command","command":"\"/usr/bin/node\" \"/opt/pigeon/scripts/pigeon-agy-hook.mjs\" \"/work/project\"","timeout":3}],
    "Stop": [{"type":"command","command":"\"/usr/bin/node\" \"/opt/pigeon/scripts/pigeon-agy-hook.mjs\" \"/work/project\"","timeout":3}]
  }
}
```

In Windows JSON, use escaped backslashes for paths. In agy, check `/hooks`, then start a conversation in that workspace and send a message. Remove the entry to stop future observations. Existing sessions are not scanned.

The adapter records start, active and idle observations in Pigeon's local catalog. Idle means the turn stopped, not that the application exited. CLI, IDE and app can share hook configuration, so an observation is not proof a specific CLI process is running or authenticated. The adapter requires one exact workspace and matching cwd. It ignores malformed or oversized input (over 64 KiB), ambiguous projects and write failures. It never opens transcripts, reads credentials, forwards prompts or injects steps. A quiet hook response does not prove discovery succeeded.

**Background answers:** presence is not permission to run a model. Antigravity's print mode can execute tools automatically; sandbox availability varies, and denied actions can still return exit code zero. Pigeon does not resume the owner's session or run unattended agy prompts through this hook. Use human review for substantive answers. No Pigeon API key is required.

Google documentation: [Hooks](https://antigravity.google/docs/hooks/), [Sign-in](https://antigravity.google/docs/install/), [CLI reference](https://antigravity.google/docs/cli/reference/), [Headless mode](https://antigravity.google/docs/cli/headless/).
