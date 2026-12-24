# Agent watch

The watch is a private view of the coding agents running on your machine: which one needs you, which are working, which are waiting for your next message, and how they relate. It lives on the **Agents** page in the app (Live graph, List and Timeline views) and in `pigeon watch` in a terminal. Nothing in it is sent to a room.

## Connect an agent

**Claude Code:** install the plugin, then start a new session.

```sh
claude plugin install pigeon --marketplace moneytosms/pigeon
```

It ships the hooks below in control mode, finds `pigeon` on your `PATH` or in `~/.local/bin`, and does nothing if Pigeon isn't installed. If you pasted Pigeon's hooks into your settings before, remove them first, or every step is reported twice. `claude plugin uninstall pigeon` removes it.

**Other agents, or by hand:** agents report through their own hook settings. Pigeon prints the setup; it never edits an agent's configuration.

```sh
pigeon watch setup claude    # JSON to merge into ~/.claude/settings.json "hooks"
pigeon watch setup codex     # a notify line for ~/.codex/config.toml
pigeon watch setup generic   # the JSON any script, plugin or agent can pipe in
```

Each hook runs `pigeon watch hook PROVIDER`. It reads the event, prints nothing, always exits 0, gives up after two seconds and never starts the daemon, so a stopped Pigeon never slows or changes an agent. Hooks set up with `--control` (Claude Code only, below) also pass on your pause, stop and messages. Agents whose hooks copy Claude Code's schema can use `pigeon watch hook codex|opencode|agy|gemini|qwen|cursor` with the same JSON.

Codex `notify` only reports finished turns, so Codex sessions show as *your turn* rather than live tool steps.

## Answer a permission prompt

When a Claude Code session in control mode asks for permission, Pigeon shows the whole request with **Allow** and **Deny**: on the **Agents** page, in the Mac menu bar, and in `pigeon watch`.

```sh
pigeon watch                          # prints the request and the line to copy
pigeon watch allow claude:SESSION 7   # 7 is the prompt's number
pigeon watch deny claude:SESSION 7
```

- The prompt in the terminal keeps working. Whichever answer comes first counts.
- An answer reaches only the prompt it was given for, once.
- Allow means this one time. For "always allow", answer in the terminal.
- Invisible and direction-changing characters are spelled out (`\u{202e}`). A request over 4,000 characters can't be shown whole, so you can deny it here but only allow it in the terminal.
- Questions and plans need more than yes or no: answer those in the terminal.
- If you allow a long command in the terminal, Pigeon still shows the prompt until that command ends, because Claude Code doesn't report the answer. Pressing Allow or Deny then does nothing.
- After 14 minutes Pigeon stops waiting and only the terminal can answer.

Any program running as you can use the owner socket, so an agent you let run any command could also answer another agent's prompt.

## Show its terminal

**Show terminal** in an agent's details, or `pigeon watch go claude:SESSION`, brings up where the agent runs: its tmux pane, Herdr pane or Orca terminal, and on a Mac the app around it. In a plain terminal tab only the app comes forward, and on Linux a plain terminal can't be shown. The hook reads the pane from its own environment, so an agent that was already running is known from its next step.

## Menu bar (Mac)

The desktop app adds a bird to the menu bar with the number of agents that need you. Its menu has each request with Allow, Deny and Show Terminal; one too long for a menu says so and opens in Pigeon. Closing the window keeps Pigeon there and keeps alerts coming. **Quit Pigeon** in that menu, or Cmd+Q, ends it. `pigeon-desktop` run from a terminal opens the same app and returns.

## Pause, stop, message and peek

Claude Code hooks can also carry your answers back. The plugin turns this on; by hand it is opt-in:

```sh
pigeon watch setup claude --control   # the same hooks, run with --control
```

Then, for that agent (in the app: open it on the Agents page):

```sh
pigeon watch pause claude:SESSION     # hold its next tool until you resume it
pigeon watch resume claude:SESSION
pigeon watch stop claude:SESSION      # end its current turn at the next step
pigeon watch say claude:SESSION Use the staging database, not prod.
pigeon watch peek claude:SESSION      # its latest reply, read from its transcript
```

- **Pause** holds the agent's next tool call inside the hook, asking Pigeon every second. Resume lets the call run. After 14 minutes the hook tells the agent you paused it and to wait, so the hook ends inside Claude Code's 15-minute timeout that setup prints.
- **Stop** ends the turn at the agent's next hook (`continue: false`), as if you pressed Esc.
- **Messages** wait until the agent's next step: after a tool or a prompt they are added to its context; when its turn would end, it keeps going with them. Up to five wait at once, 2,000 characters each, and you can cancel one before it is delivered. Helpers never take them. An agent sitting at its prompt gets them when it next runs, so type in its terminal if it is idle.
- **Peek** reads the latest reply from the agent's own transcript (only a file named `<session>.jsonl` inside a `projects` folder, only its last 512 KB) when you ask, and shows up to 4,000 characters. Nothing read is kept.

Control mode fails open: if Pigeon isn't running or doesn't answer, the hook prints nothing and the agent carries on. Hooks still report over the owner socket only, and pauses, stops and messages come only from you, in the app or the CLI, never from a room. A session that ends drops whatever was waiting for it.

## Review changes

Open an agent and choose **Changes** to see the files changed in its folder against `HEAD` (staged, unstaged and new), with line counts, then pick one to see its patch. With control mode on, **Send feedback** passes your notes on that file to the agent as a message, delivered at its next step. From a terminal:

```sh
pigeon watch changes claude:SESSION
pigeon watch diff claude:SESSION src/lib.rs
pigeon watch say claude:SESSION "Review of src/lib.rs: keep the old name."
```

Git runs with the same guard as the providers' project evidence: no user or system config, no hooks, pager, external diff or text conversion, no network, and a repository whose config defines content filters is refused. Hidden and sensitive file names (such as `.env` or key files) are counted but never listed or shown, and only files on the list can be opened. Patches are read when you ask, cut at 256 KB and never kept. Pull requests are not looked up.

## What is kept

For each agent: provider, session id, subagent id and type, folder, branch (read from `.git/HEAD` without running Git), state, the tool name, a file name or web host, counts, and the last 40 steps. A short hash of each tool call notices repeats.

It also keeps the ids of the tmux, Herdr or Orca pane and the Mac app the agent runs in, with the path of the program that can show that pane.

Prompts, shell commands, tool input and output, edits and answers are dropped inside the hook process. The one exception is an open permission prompt in control mode: its request goes to the daemon so you can read it, stays in memory only, and is dropped once the prompt is over. It is never written to disk or sent to a room. The registry is `watch.json` in the daemon home, mode 0600, at most 200 agents. Hooks can only report over the owner socket; the web and desktop views can read, rename and forget, not report.

States: **needs you** (permission prompt or question, a failure, the same tool call five times in a row, or a working agent silent for ten minutes), **working**, **your turn** (finished a turn), **finished**. Freshness is *live* (under 2 minutes), *recent* (under an hour) or *stale*: a report is evidence, not proof the process still runs.

## Alerts

When an agent starts to need you (a permission prompt or question, a failure, a possible loop or ten silent minutes), Pigeon shows a system notification, or an in-window notice when system notifications are off or Pigeon is in front. On a Mac, allow them once in **Settings › Notifications**. If you updated from 0.9 with `pigeon update` and nothing asks for permission, run the [install command](../README.md#install) once more. Choosing it opens **Agents**. Each wait, and each new permission prompt, alerts once; nothing alerts on the first look, while the Agents page is in front, in Do not disturb or Auto, or with notifications off. With **Show message text in notifications** off, the alert says only which agent needs you, not why.

**Settings › Notifications** has **Alert me when an agent needs you** (on by default) and **Play a sound with agent alerts** (off by default). The sound is a short chirp made in the app; it never plays a file or address. From a terminal:

```sh
pigeon notify agents on|off
pigeon notify sound on|off
```

The app keeps checking every few seconds while its window is open, and about every 15 seconds while it is hidden or, on a Mac, closed.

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
| `watch_control` | `key,action,text?,id?` | The watch view. `action` is `pause`, `resume`, `stop`, `message` (with `text`), `cancel` (with the message `id`), or `allow` and `deny` (with the prompt `id` from the agent's `asks`). Control-mode agents only. |
| `watch_focus` | `key` | `{shown}`: brings up the agent's terminal. |
| `watch_changes` | `key` | `{state,files,withheld,not_listed}` for the agent's folder, or `{state:"unknown",reason}`. |
| `watch_diff` | `key,file` | `{state,path,patch,cut}` for one listed file. |
| `watch_peek` | `key` | `{text,at,cut}`: the latest reply, read now from the transcript. Control-mode agents only. |
| `watch_poll` | Owner socket only: `provider,session,ask?,fingerprint?` | `{state}`: `hold`, `stop` or `go`, for a hook holding a paused tool; with `ask`, also `allow` or `deny` for that permission prompt. |
| `watch_event` | Owner socket only: `provider,session,event,agent?,sub?,tool?,detail?,fingerprint?,why?,folder?,branch?,title?,parent?,control?,hook?,transcript?,ask?,ask_cut?,terminal?` | `{ok:true}`, plus `{directive,text?,id?}` for a control-mode hook |

Events: `start prompt tool tool_done tool_failed waiting idle done failed end sub_start sub_stop`.
