# Agent watch

The watch is a private view of the coding agents running on your machine: which one needs you, which are working, which are waiting for your next message, and how they relate. It lives on the **Agents** page in the app (Live graph, List and Timeline views) and in `pigeon watch` in a terminal. Nothing in it is sent to a room.

## Connect an agent

Agents report through their own hook settings. Pigeon prints the setup; it never edits an agent's configuration.

```sh
pigeon watch setup claude    # JSON to merge into ~/.claude/settings.json "hooks"
pigeon watch setup codex     # a notify line for ~/.codex/config.toml
pigeon watch setup generic   # the JSON any script, plugin or agent can pipe in
```

Each hook runs `pigeon watch hook PROVIDER`. It reads the event, prints nothing, always exits 0, gives up after two seconds and never starts the daemon, so a stopped Pigeon never slows or changes an agent. Agents whose hooks copy Claude Code's schema can use `pigeon watch hook codex|opencode|agy|gemini|qwen|cursor` with the same JSON.

Codex `notify` only reports finished turns, so Codex sessions show as *your turn* rather than live tool steps.

## What is kept

For each agent: provider, session id, subagent id and type, folder, branch (read from `.git/HEAD` without running Git), state, the tool name, a file name or web host, counts, and the last 40 steps. A short hash of each tool call notices repeats.

Prompts, shell commands, tool input and output, edits and answers are dropped inside the hook process. The registry is `watch.json` in the daemon home, mode 0600, at most 200 agents. Hooks can only report over the owner socket; the web and desktop views can read, rename and forget, not report.

States: **needs you** (permission prompt or question, a failure, the same tool call five times in a row, or a working agent silent for ten minutes), **working**, **your turn** (finished a turn), **finished**. Freshness is *live* (under 2 minutes), *recent* (under an hour) or *stale*: a report is evidence, not proof the process still runs.

## Alerts

When an agent starts to need you (a permission prompt or question, a failure, a possible loop or ten silent minutes), Pigeon shows a system notification, or an in-window notice when system notifications are off. Choosing it opens **Agents**. Each wait alerts once; nothing alerts on the first look, while the Agents page is in front, in Do not disturb or Auto, or with notifications off. With **Show message text in notifications** off, the alert says only which agent needs you, not why.

**Settings › Notifications** has **Alert me when an agent needs you** (on by default) and **Play a sound with agent alerts** (off by default). The sound is a short chirp made in the app; it never plays a file or address. From a terminal:

```sh
pigeon notify agents on|off
pigeon notify sound on|off
```

The app keeps checking every few seconds while its window is open, and about every 15 seconds while it is hidden.

## Cost per agent

With usage turned on (**Usage** page, or `pigeon usage on`), each top-level agent shows its estimated cost and tokens, read from the same local transcripts as the Usage page and matched by provider and session id. A session's helpers write to that session, so the total includes them; subagents show none of their own. A `+` after the cost means some tokens came from a model without a known price. Scripts and agents without a local transcript show nothing. The Agents page also shows the estimated total across agents. `pigeon watch` prints the cost at the end of each line, and `pigeon --json watch` has `usage` on each agent and `usage_on` on the view.

## Names and sprites

Every agent gets a stable bird name (`Hazel Egret`) and a pixel sprite and color from its id. Subagents take their parent's look and are named `Parent · Explore`.

```sh
pigeon --json watch                                    # keys such as claude:SESSION
pigeon watch name claude:SESSION Docs bot --sprite owl --color teal --task "Write the guide"
pigeon watch name --folder ~/Projects/sva Sva crew     # every agent that starts there: Sva crew, Sva crew 2…
pigeon watch forget finished
```

Sprites: pigeon, owl, crow, parrot, robot, ghost, slime, cat. Colors: coral, amber, lime, teal, sky, violet, rose, slate. In the app, open an agent and choose **Name and look**.

## Pins, tags and groups

Pin an agent to keep it at the top of the list, whatever its state (finished pinned agents stay visible). Tags are short words, up to six per agent or folder; a folder's tags apply to every agent there, and helpers take their parent's pin and tags. In the app, open an agent and choose **Pin**, or **Name and look** for tags. In **List**, group by state, folder or tag, and search by name, task, folder, state or tag (`#release` matches that tag only).

```sh
pigeon watch pin claude:SESSION
pigeon watch unpin claude:SESSION
pigeon watch tag claude:SESSION release docs   # no tags clears them
pigeon watch tag --folder ~/Projects/sva sva
```

## Views

- **Live:** graph of agents and subagents, one live line each: folders on the left, agents in the middle, subagents (and their subagents) to the right. Edges to working agents move.
- **List:** needs you first, then working, your turn and finished, with subagents under their parent. Open one for its branch, counts and recent steps.
- **Timeline:** the latest steps of every agent, newest first.
- **Ask:** private questions to one of your own provider's sessions. Nothing goes to a room.

The **Agents** sidebar item shows how many agents need you.

## Owner API

| Operation | Fields | Reply data |
|---|---|---|
| `watch` | none | `{agents,folders,timeline,counts,needs_you,sprites,colors,now}` |
| `watch_label` | `key,scope?,name?,sprite?,color?,task?,pinned?,tags?` | The watch view. `scope` is `agent` (default, key is the agent key) or `folder` (key is the folder). An empty field clears it; `pinned` is a boolean and `tags` a list of up to six (an empty list clears them). |
| `watch_forget` | `key` | The watch view. `finished` drops every finished agent. |
| `watch_event` | Owner socket only: `provider,session,event,agent?,sub?,tool?,detail?,fingerprint?,why?,folder?,branch?,title?,parent?` | `{ok:true}` |

Events: `start prompt tool tool_done tool_failed waiting idle done failed end sub_start sub_stop`.
