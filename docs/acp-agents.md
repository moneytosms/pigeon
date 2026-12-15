# ACP agents

Pigeon can ask 17 more coding agents through the
[Agent Client Protocol](https://agentclientprotocol.com) (ACP). Each one is
**off by default**, **approval-only** and **untested with a signed-in account**.
Claude Code, Codex, OpenCode and Antigravity keep their own adapters
([providers.md](providers.md)).

## Turn one on

Set a comma-separated list of IDs in the environment of the Pigeon daemon,
then restart it from that shell:

```sh
pigeon daemon stop
PIGEON_ACP_AGENTS=gemini,goose pigeon daemon start
pigeon providers
```

A daemon started by the desktop app keeps the app's environment, so start it
from a shell as above to try an agent.

An agent that is off still shows in **Providers** if its binary is found, but
Pigeon never runs it, not even `--version`. Sign in with the agent's own
command, outside Pigeon. Pigeon never asks for a key or token.

| ID | Agent | Binary | Launch arguments |
| --- | --- | --- | --- |
| `gemini` | Gemini CLI | `gemini` | `--acp --approval-mode default` |
| `qwen` | Qwen Code | `qwen` | `--acp` |
| `goose` | goose | `goose` | `acp` |
| `kimi` | Kimi CLI | `kimi` | `acp` |
| `kilo` | Kilo Code | `kilo` | `acp` |
| `cline` | Cline | `cline` | `--acp` |
| `auggie` | Auggie (Augment) | `auggie` | `--acp` |
| `codebuddy` | CodeBuddy Code | `codebuddy` | `--acp` |
| `copilot` | GitHub Copilot CLI | `copilot` | `--acp` |
| `cursor` | Cursor Agent | `cursor-agent` | `--disable-auto-update acp` |
| `devin` | Devin | `devin` | `acp --process-model in-process` |
| `droid` | Factory Droid | `droid` | `exec --output-format acp` |
| `hermes` | Hermes Agent | `hermes` | `acp` |
| `kiro` | Kiro CLI | `kiro-cli` | `acp --agent-engine v3 --auth-method cli` |
| `mimo` | MiMo Code | `mimo` | `acp` |
| `qoder-cn` | Qoder CLI (China) | `qoderclicn` | `--acp` |
| `dsh` | DeepSeek Harness | `dsh` | `--profile acp` |

The launch vectors come from [Orca](https://github.com/stablyai/orca)'s
per-agent ACP launch specs (MIT) and the vendors' docs. They are fixed in
[`acp.rs`](../crates/daemon/src/provider/acp.rs). A room, a model, a webview
or the environment can't add an agent, a path or a flag. Binaries are found
only in owner-controlled absolute `PATH` entries, like the native adapters.

## What one turn does

1. Start the fixed command in a new private, empty scratch directory, with a
   minimal environment (`HOME`, a short `PATH`, `LANG`, `NO_COLOR`).
2. `initialize` with file read, file write and terminal capabilities **off**.
3. `session/new` in the scratch directory with **no MCP servers**.
4. Switch the session to a read-only mode the agent advertises: a mode or
   `mode` config option named `plan`, `ask`, `read-only` (or `architect` for
   Kilo). **No such mode, no question.**
5. Send the same bounded prompt as other adapters: up to five filtered project
   excerpts, or session status and time only. Never a path to browse.
6. Keep only text from `agent_message_chunk`, up to 8 KB, after `end_turn`.

The process is killed and the turn discarded on any tool call or tool update,
any request from the agent (permission, file, terminal or other), a switch out
of read-only mode, another session's update, non-text content, or an unknown
update. Pigeon never answers an agent's request.

Session queries use `session/list` only when the agent advertises it, for the
exact project directory. A listed session is shown as **recent**, never
running, because ACP has no common liveness signal. Titles and raw IDs stay
in the daemon.

## Limits

- **Approval-only.** Never used for automatic replies. The owner approves a
  question before it runs and the answer before it is sent.
- **Not a sandbox.** ACP can't turn off a vendor's built-in tools, hooks,
  extensions or global settings. A plan mode can still read files. Pigeon
  stops at the first tool event it sees, but an agent may act before it
  reports. Use an agent only if you trust its installation, settings and
  account policy, and a project you can share with that vendor.
- **No login check.** ACP has no common sign-in status, so `signed_in` is
  always unknown.
- **Unverified.** Only an offline double was tested
  (`cargo test -p pigeon-daemon provider::acp`). Some agents may not offer a
  read-only mode over ACP and will refuse every question. Record live
  results as described in [providers.md](providers.md) before relying on one.

## Not supported

- **Freebuff and Codebuff**: interactive terminal only. No headless mode and no
  ACP yet ([CodebuffAI/freebuff#947](https://github.com/CodebuffAI/freebuff/issues/947)).
  Pigeon doesn't drive terminals or take API keys, so it can add them only
  once they ship ACP.
- **Terminal-only agents in Orca** (Amp, Aider, Crush, Pi, Continue, Grok,
  Rovo Dev and others): same reason. Orca runs them in a terminal pane.
- **Registry installs**: Pigeon never downloads or installs an agent, even
  from the official ACP registry.
- **Adapter shims** for Claude Code or Codex over ACP: Pigeon uses their
  native interfaces instead.
