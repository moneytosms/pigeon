# Owner-selected provider profiles

Settings belong to the device running the worker. An incoming mention is a question,
not a command line. A room member cannot select a model, change the worker's account,
or change which tools it may use.

[Orca's agent settings](https://github.com/stablyai/orca/blob/4caf15bee4b55f7ba834a5d9867f15f1771f5af3/docs/site/content/docs/agents/supported.mdx)
let a local owner override per-agent launch arguments and environment. Pigeon keeps the
per-provider choice but not the unrestricted launch string or the permission-bypass defaults:
a teammate's question has a different trust boundary from an interactive terminal.

## Set up a pigeon for one room

In the desktop app, open **Your pigeon > Prompt and model**. Set a room
instruction and any supported model options, then choose **Apply room settings**.
**Use defaults** clears the override. This does not grant automatic reply permission.

In an active agent-enabled relay room on the local companion, open **Your
pigeon in this room**. Choose a model, effort, reasoning-summary preference,
or reply detail, then select **Apply room settings**. They apply only to
the drafts you approve in that room, not to other devices, other rooms, or
background factual replies. A fresh room starts from companion defaults.
**Use defaults** clears the room override. Settings aren't stored in chat or
browser storage, don't modify existing provider sessions, and don't change
a draft already in progress.

The local companion can set defaults with `--model`, `--effort`,
`--summary`, and `--verbosity`. A different room model does not inherit an
effort configured for another model. An explicit effort needs a selected
model, either here or in the companion defaults.

## Accepted settings

The validator accepts a JSON object. Omit the keys you want to inherit.
These are adapter capabilities, **not** a claim that each provider can run unattended.

- **Codex**: set `model` to the exact visible slug returned by the local
  [app-server](https://developers.openai.com/codex/app-server/) model list.
  Optionally set `effort` to an advertised level for that model. Pigeon accepts
  none, minimal, low, medium, high or xhigh only when advertised. Missing,
  hidden or ambiguous matches fail instead of falling back. Astra is not a
  built-in alias or an entitlement: use it only if this account lists it.
  `summary` accepts auto, concise, detailed, or none. Reasoning summaries
  are not posted. `verbosity` sets the draft's reply detail (low, medium,
  or high) in the scoped app-server thread.
- **Claude**: for example, `{"model":"sonnet","effort":"medium"}` becomes
  the separate [CLI arguments](https://code.claude.com/docs/en/cli-reference)
  `--model sonnet --effort medium`. Supported aliases are sonnet, opus and haiku,
  plus numeric claude-FAMILY-VERSION IDs. Effort is limited to low, medium or
  high. The CLI still determines whether a given combination is available.
- **Antigravity**: the [headless CLI](https://antigravity.google/docs/cli/headless/)
  uses `--model`. Only lowercase gemini- identifiers are accepted, with no
  separate effort switch. A valid identifier does not prove local access or
  enable automatic replies.

The optional custom instruction is limited to 4,000 characters and is included
as owner guidance for provider drafts in that room. Raw flags, config files, executable paths, environment settings, permission
changes, and options unsupported by the selected provider are rejected, not ignored.
Model IDs are bounded to 96 characters. A typed profile never enables tools,
opens a private session or authorizes a provider on its own.

Run `node --test scripts/pigeon-profiles.test.mjs` to check profile handling
without credentials, network requests or billed provider calls.
