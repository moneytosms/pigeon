# Claude Code: connect a project

This bridge answers **activity** questions, not questions about the contents of a Claude session. A fresh event can show that a teammate's Claude session is working or idle. It cannot prove that a feature shipped, tests passed or a particular person is online.

1. From a trusted Pigeon checkout on Node 24, replace the example project with the directory where you run Claude Code:

   ```sh
   node scripts/pigeon-claude-hook.mjs --settings /absolute/project
   ```

2. Review the printed JSON and merge its five hook entries into that project's local `.claude/settings.local.json`. Append to existing event arrays, do not overwrite other hooks. Keep this file off Git. The command contains absolute paths, so regenerate it if you move Pigeon or Node. If a path contains shell metacharacters, setup fails instead of emitting an unsafe command.
3. Start Claude Code in that directory. Check the hooks in Claude's hook manager. After starting a turn, run:

   ```sh
   node scripts/pigeon-claude-hook.mjs --status /absolute/project
   ```

   Expect `active` on start or prompt, `idle` on stop (including failure), and `unknown` after exit, stale activity or ambiguous matches. These are observations, not an online heartbeat.
4. To use this as a local activity source, add `--project /absolute/project --observe claude` to the Pigeon bridge. Removing the five Pigeon entries and restarting Claude stops updates. Previously recorded observations age out independently of room lifetime.

## What crosses the boundary

[Claude's hook payload](https://code.claude.com/docs/en/hooks#common-input-fields) can contain raw prompts, paths and replies. The local adapter reads at most 64 KiB of accepted JSON, matches the exact configured working directory, ignores subagent events and projects only a session handle and lifecycle state into the local catalog. It never opens transcripts, reads source files, or sends a hook payload to the room. Oversized or invalid events are dropped with a generic non-blocking diagnostic. Activity alone does not grant permission to share or run anything.

## Why model generation stays blocked

An existing login check is not an inference permission. [Print mode](https://code.claude.com/docs/en/headless) can load hooks and plugins; bare mode excludes the Claude subscription login. The [CLI reference](https://code.claude.com/docs/en/cli-reference) documents restricted mode, safe mode, empty built-in tools and MCP restrictions, but managed configuration can still apply. [Managed hooks](https://code.claude.com/docs/en/hooks#disable-all-hooks) cannot be switched off by local settings. Without verified isolation before a question reaches the provider, Pigeon does not launch a headless Claude worker or resume your session. Local model and effort preferences do not change that decision. No API keys or OAuth tokens are imported.

Run `node --test scripts/pigeon-claude.test.mjs` for fixture and child-process checks. These simulate Claude lifecycle events in an isolated home, not a live Anthropic account.
