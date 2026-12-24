//! Help text, per-command usage and plain-language error hints for the CLI.

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const OVERVIEW: &str = r#"Pigeon. Watch your agents, keep your board, and ask your team's pigeons.

Usage: pigeon [--json] COMMAND [OPTIONS]

Get started
  name NAME                      Set the display name others see
  tui [--room ROOM]              Terminal chat (F1 inside for keys)
  web                            Local browser window (desktop package)
  daemon start | status | stop   Manage your background daemon
  daemon autostart on | off | status   Start the daemon when you log in
  update [--check]               Install the newest release (install.py installs)

Rooms
  rooms                          Your rooms with unread and mention counts
  invite [--name NAME] [--expires 30m|2h|24h|7d] [--ends 24h|48h|7d|none]
                                 Create a room and an invite link to send
  invite --room ROOM             Another invite for a room you host
  join [LINK]                    Ask to join (paste the link when asked)
  members --room ROOM            Members and join requests
  approve [NAME] | decline [NAME] | remove NAME
  rename --room ROOM NAME        Host: rename the room for everyone
  extend --room ROOM --ends 24h|48h|7d|none   Host: change a scheduled end
  end --room ROOM --confirm ROOM_ID           Host: end the room now (final)
  leave --room ROOM --confirm ROOM_ID         Leave and delete your copy
  read --room ROOM               Mark a room read on this device

Messages
  send [--room ROOM] [--channel CH] TEXT   Without --room: your Local room
  send --room ROOM --target MEMBER_ID QUESTION   Ask a teammate's pigeon
  send --room ROOM --reply-to MESSAGE_ID TEXT
  tail [--room ROOM] [--channel CH] [--limit N] [--follow]
  search [--room ROOM] [--limit N] WORDS   Messages with every word
  notify [on | off] | notify preview on | off | notify mute | unmute --room ROOM
  notify agents on | off | notify sound on | off   Alerts when an agent needs you

Channels
  channels --room ROOM           Channels in display order
  channel create | rename | archive | unarchive | move | category
  channel topic | context | mute | unmute   (see pigeon help channel)
  pin | unpin --room ROOM [--channel CH] MESSAGE_ID   Host only
  pins --room ROOM [--channel CH]

Your pigeon (answers teammates' questions)
  providers                      Installed agents and sign-in state
  bind --room ROOM --provider ID (--project PATH | --projects NAMES)
  settings --room ROOM           Binding, trust and pause state
  inbox | log [--room ROOM]      Requests waiting for you, or the sent log
  review REQUEST_ID prepare | decline | approve [EDITED_TEXT]
  trust --room ROOM MEMBER_ID on | off
  pause [--room ROOM] on | off   Pause or resume trusted auto-replies
  clear --room ROOM              Drop a room's binding, trust, requests and log
  autonomy [--room ROOM] [ask | draft | auto | rules JSON]
  autonomy provider ID on | off  Let a provider run with nobody watching

Your own agents (private)
  ask --provider ID --project PATH QUESTION
  sessions --provider ID --project PATH
  query --provider ID --project PATH --session-id ID QUESTION
  cancel REQUEST_ID              Cancel an ask or query you named with --request-id
  watch [name | forget | setup]  Your running agents, names and sprites (pigeon watch --help)
  watch pause | resume | stop | say | peek KEY   Control agents set up with --control

Board (private to you)
  board [progress | kanban | lanes | activity | metrics]   See pigeon board --help
  usage [on | off | otel on | off]               Tokens, cost estimate, limits

Network
  relay [list] | relay add | remove HTTPS_URL | relay clear | relay only on | off

ROOM is a room ID, a unique ID prefix or an exact room name. CH is a channel
ID or name (#general, frontend). Only the host edits channels. Topics and
context are shown to members as text; agents never take them as instructions,
and they grant no access.
Run pigeon help COMMAND for details and an example. --json prints one line of
JSON (see docs/lean.md). Use -- before text that starts with '-'.
Legacy offline sample: pigeon demo. Version: pigeon --version."#;

pub struct Command {
    pub name: &'static str,
    pub usage: &'static str,
    pub about: &'static str,
    pub example: &'static str,
}

const fn cmd(
    name: &'static str,
    usage: &'static str,
    about: &'static str,
    example: &'static str,
) -> Command {
    Command {
        name,
        usage,
        about,
        example,
    }
}

pub const COMMANDS: &[Command] = &[
    cmd(
        "daemon",
        "pigeon daemon start | status | stop | autostart on | off | status",
        "Start, check or stop your local background daemon. Other commands start it when needed; status and stop never start it. autostart on starts it when you log in (opt-in); off undoes that.",
        "pigeon daemon autostart on",
    ),
    cmd(
        "tui",
        "pigeon tui [--room ROOM]",
        "Open terminal chat. Press F1 inside for keyboard help. Ctrl+C closes the TUI and leaves the daemon running.",
        "pigeon tui --room Sprint",
    ),
    cmd(
        "web",
        "pigeon web",
        "Open your workspace in a local browser window (desktop package or pnpm web from source). Keep the URL private; Ctrl+C revokes its access.",
        "pigeon web",
    ),
    cmd(
        "name",
        "pigeon name NAME",
        "Set the display name other members see.",
        "pigeon name Mira",
    ),
    cmd(
        "send",
        "pigeon send [--room ROOM] [--channel CH] [--target MEMBER_ID | --reply-to MESSAGE_ID] TEXT",
        "Send a message, to #general unless --channel names another. Without --room it goes to your Local room, which stays on this device. With --target, the message asks that member's pigeon; they review the draft before anything is published. --reply-to answers one message.",
        "pigeon send --room Sprint --channel frontend \"Ready to test\"",
    ),
    cmd(
        "tail",
        "pigeon tail [--room ROOM] [--channel CH] [--limit N] [--follow]",
        "Show recent messages, oldest first. N is 1 to 100. --follow keeps printing new messages until Ctrl+C.",
        "pigeon tail --room Sprint --limit 20 --follow",
    ),
    cmd(
        "search",
        "pigeon search [--room ROOM] [--limit N] WORDS",
        "Find messages that contain every word, newest first. N is 1 to 50.",
        "pigeon search --room Sprint release notes",
    ),
    cmd(
        "notify",
        "pigeon notify [on | off] | pigeon notify preview on | off | pigeon notify mute | unmute --room ROOM",
        "Turn mention and request notifications on or off, show message text in them, or silence one room. `notify agents on|off` alerts when a local agent starts to need you; `notify sound on|off` adds a short chirp to those alerts.",
        "pigeon notify mute --room Sprint",
    ),
    cmd(
        "rooms",
        "pigeon rooms",
        "List your shared rooms with their state, unread and mention counts, members and join requests.",
        "pigeon rooms",
    ),
    cmd(
        "members",
        "pigeon members --room ROOM",
        "List a room's members and pending join requests, with the member IDs that approve, decline, remove and trust take.",
        "pigeon members --room Sprint",
    ),
    cmd(
        "invite",
        "pigeon invite [--name NAME] [--as YOUR_NAME] [--expires 30m|2h|24h|7d] [--ends 24h|48h|7d|none] | pigeon invite --room ROOM [--expires TIME]",
        "Create a room and a one-use invite, or another invite for a room you host. New rooms are called \"<your name>'s room\" unless you name them. An invite expires after 24h unless --expires sets 5m to 7d. --ends schedules the end of a new room (default none: the host ends it). Send the link privately; you let in whoever asks with it. On a terminal you're asked for your display name if you haven't set one.",
        "pigeon invite --name Sprint --expires 2h",
    ),
    cmd(
        "join",
        "pigeon join [LINK] [--as YOUR_NAME] [--no-wait]",
        "Ask to join a room with an invite. Run it with no link to paste the link when asked, which keeps it out of your shell history. It's fine if the link was wrapped or has quotes around it. On a terminal it waits until the host lets you in; --no-wait returns at once.",
        "pigeon join",
    ),
    cmd(
        "approve",
        "pigeon approve [NAME] [--room ROOM]",
        "Let a waiting person into a room you host. With no name, it's the one person waiting. NAME can also be the start of their member ID. Confirm who they are separately first.",
        "pigeon approve Jo",
    ),
    cmd(
        "decline",
        "pigeon decline [NAME] [--room ROOM]",
        "Turn down a request to join a room you host.",
        "pigeon decline Jo",
    ),
    cmd(
        "remove",
        "pigeon remove NAME [--room ROOM]",
        "Remove a member from a room you host. It stops future access; it can't erase copies they already have.",
        "pigeon remove Jo --room Sprint",
    ),
    cmd(
        "rename",
        "pigeon rename --room ROOM NAME",
        "Host: rename the room for everyone.",
        "pigeon rename --room Sprint \"Sprint 12\"",
    ),
    cmd(
        "extend",
        "pigeon extend --room ROOM --ends 24h|48h|7d|none",
        "Host: push back or remove a room's scheduled end.",
        "pigeon extend --room Sprint --ends 7d",
    ),
    cmd(
        "end",
        "pigeon end --room ROOM --confirm ROOM_ID",
        "Host: end the room now for everyone. It is final and deletes the room; --confirm must repeat the room ID.",
        "pigeon end --room Sprint --confirm ROOM_ID",
    ),
    cmd(
        "leave",
        "pigeon leave --room ROOM --confirm ROOM_ID",
        "Leave a room and delete your copy. --confirm must repeat the room ID.",
        "pigeon leave --room Sprint --confirm ROOM_ID",
    ),
    cmd(
        "read",
        "pigeon read --room ROOM",
        "Mark a room read on this device.",
        "pigeon read --room Sprint",
    ),
    cmd(
        "channels",
        "pigeon channels --room ROOM",
        "List a room's channels in display order, with topics, context and pin counts.",
        "pigeon channels --room Sprint",
    ),
    cmd(
        "channel",
        "pigeon channel create --room ROOM [--category LABEL] NAME | rename --room ROOM CH NAME | archive | unarchive --room ROOM CH | move --room ROOM CH POSITION | category --room ROOM CH [LABEL] | topic --room ROOM CH [TOPIC] | context --room ROOM CH FIELD [TEXT] | mute | unmute --room ROOM CH",
        "Manage channels. Only the host creates or edits them; no TOPIC or TEXT clears it. FIELD is purpose, repository, workstream, conventions or owners. mute stops your pigeon answering in that channel, on this device only.",
        "pigeon channel create --room Sprint frontend",
    ),
    cmd(
        "pin",
        "pigeon pin --room ROOM [--channel CH] MESSAGE_ID",
        "Host: pin a message in a channel.",
        "pigeon pin --room Sprint MESSAGE_ID",
    ),
    cmd(
        "unpin",
        "pigeon unpin --room ROOM [--channel CH] MESSAGE_ID",
        "Host: unpin a message.",
        "pigeon unpin --room Sprint MESSAGE_ID",
    ),
    cmd(
        "pins",
        "pigeon pins --room ROOM [--channel CH]",
        "List pinned messages, oldest pin first.",
        "pigeon pins --room Sprint",
    ),
    cmd(
        "providers",
        "pigeon providers",
        "Check which coding agents are installed and signed in. Sign in through each provider's own app; never give Pigeon a key.",
        "pigeon providers",
    ),
    cmd(
        "bind",
        "pigeon bind --room ROOM --provider ID (--project PATH | --projects NAMES)",
        "Choose one folder or a comma-separated list of named projects from Your pigeon. Changing access resets trust and automatic replies.",
        "pigeon bind --room Sprint --provider codex --project .",
    ),
    cmd(
        "settings",
        "pigeon settings --room ROOM",
        "Show a room's binding, trusted members and whether auto-replies are paused.",
        "pigeon settings --room Sprint",
    ),
    cmd(
        "inbox",
        "pigeon inbox [--room ROOM]",
        "Show teammates' questions waiting for you, newest first.",
        "pigeon inbox --room Sprint",
    ),
    cmd(
        "log",
        "pigeon log [--room ROOM]",
        "Show answers your pigeon sent automatically to trusted members.",
        "pigeon log",
    ),
    cmd(
        "review",
        "pigeon review REQUEST_ID prepare | decline | approve [EDITED_TEXT]",
        "Prepare a private draft for a request, then approve it (optionally with your edited text) or decline. Only approved text reaches the room.",
        "pigeon review REQUEST_ID approve \"Tests run with sh scripts/check.sh\"",
    ),
    cmd(
        "trust",
        "pigeon trust --room ROOM MEMBER_ID on | off",
        "Allow or stop automatic replies to one member under the room's default rule. Trust alone never makes your pigeon run on its own.",
        "pigeon trust --room Sprint MEMBER_ID off",
    ),
    cmd(
        "pause",
        "pigeon pause [--room ROOM] on | off",
        "Pause or resume automatic replies, in every room or just one.",
        "pigeon pause on",
    ),
    cmd(
        "autonomy",
        "pigeon autonomy [--room ROOM] [ask | draft | auto | rules JSON] | pigeon autonomy provider ID on | off",
        "Show or set how far your pigeon goes on its own in a room. ask (default): you start and send each reply. draft: it drafts on its own, you send. auto: it drafts and sends when your rules and the fixed checks allow. A provider must also be switched on to run with nobody watching.",
        "pigeon autonomy --room Sprint draft",
    ),
    cmd(
        "clear",
        "pigeon clear --room ROOM",
        "Drop a room's binding, trust, requests and log on this device.",
        "pigeon clear --room Sprint",
    ),
    cmd(
        "ask",
        "pigeon ask --provider ID --project PATH [--request-id ID] QUESTION",
        "Ask your own provider a read-only question about a project. Nothing is shared with a room.",
        "pigeon ask --provider codex --project . \"How are tests run?\"",
    ),
    cmd(
        "sessions",
        "pigeon sessions --provider ID --project PATH",
        "List your provider's sessions for a project.",
        "pigeon sessions --provider codex --project .",
    ),
    cmd(
        "query",
        "pigeon query --provider ID --project PATH --session-id ID [--request-id ID] QUESTION",
        "Ask a question about one of your sessions without taking it over.",
        "pigeon query --provider codex --project . --session-id ID \"What changed?\"",
    ),
    cmd(
        "cancel",
        "pigeon cancel REQUEST_ID",
        "Cancel an ask or query you started with --request-id, from another terminal.",
        "pigeon cancel my-question",
    ),
    cmd(
        "update",
        "pigeon update [--check]",
        "Install the newest Pigeon release over a copy installed with install.py, restarting the daemon if it ran. --check only looks.",
        "pigeon update --check",
    ),
    cmd(
        "relay",
        "pigeon relay [list] | pigeon relay add | remove HTTPS_URL | pigeon relay clear | pigeon relay only on | off",
        "Show or change your Iroh relays. Add up to 4 of your own; clear returns to the built-in relays. relay only on (the default) hides your direct addresses.",
        "pigeon relay add https://relay.example.com",
    ),
    cmd(
        "board",
        "pigeon board [progress | kanban | lanes | activity | metrics]",
        "Show your private board: goals from GitHub milestones, labels, repos or projects, Markdown checklists and lists kept in Pigeon. Nothing is sent to a room. Run pigeon board --help for adding and changing goals.",
        "pigeon board kanban",
    ),
    cmd(
        "usage",
        "pigeon usage [on | off | otel on | off]",
        "Show token use, an estimated cost and limits for your local agents. Read from their own local logs; nothing is sent to a room. Run pigeon usage --help for limits and OpenTelemetry export.",
        "pigeon usage",
    ),
    cmd(
        "watch",
        "pigeon watch [name KEY NAME | forget KEY|finished | setup claude|codex|generic | pause|resume|stop|peek KEY | say KEY TEXT]",
        "See the agents on this computer: who needs you, who is working and who is done, with a name and sprite for each. Hooks report only events and ids, never prompts or output, except an open permission prompt, which stays in memory. With the Claude Code plugin or hooks from `pigeon watch setup claude --control`, you can also answer permission prompts, pause, stop or message an agent and peek at its latest reply. Run pigeon watch --help for naming and setup.",
        "pigeon watch setup claude",
    ),
    cmd(
        "help",
        "pigeon help [COMMAND]",
        "Show the command list, or details and an example for one command.",
        "pigeon help send",
    ),
];

const ALIASES: &[(&str, &str)] = &[
    ("profile", "name"),
    ("status", "daemon"),
    ("stop", "daemon"),
    ("start", "daemon"),
];

pub fn find(word: &str) -> Option<&'static Command> {
    let word = ALIASES
        .iter()
        .find(|(alias, _)| *alias == word)
        .map_or(word, |(_, name)| *name);
    COMMANDS.iter().find(|c| c.name == word)
}

pub fn topic(word: &str) -> Result<String, String> {
    let c = find(word).ok_or_else(|| unknown(word))?;
    Ok(format!(
        "Usage: {}\n\n{}\n\nExample:\n  {}",
        c.usage, c.about, c.example
    ))
}

pub fn usage(word: &str, problem: &str) -> String {
    match find(word) {
        Some(c) => format!(
            "{problem}\nUsage: {}\nSee pigeon help {} for an example.",
            c.usage, c.name
        ),
        None => problem.to_owned(),
    }
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(prev + usize::from(ca != *cb));
            prev = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

pub fn suggest(word: &str) -> Option<&'static str> {
    if word.is_empty() || word.chars().count() > 32 {
        return None;
    }
    let word = word.to_lowercase();
    let names = COMMANDS
        .iter()
        .map(|c| c.name)
        .chain(ALIASES.iter().map(|(a, _)| *a));
    let mut best: Option<(usize, &'static str)> = None;
    for name in names {
        let d = if name.starts_with(&word) && word.len() >= 2 {
            0
        } else {
            distance(&word, name)
        };
        if d <= 2 && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, name));
        }
    }
    best.map(|(_, name)| name)
}

pub fn unknown(word: &str) -> String {
    let shown = super::commands::clean(word);
    match suggest(word) {
        Some(name) => format!(
            "unknown command '{shown}'. Did you mean pigeon {name}?\nRun pigeon help for every command."
        ),
        None => format!("unknown command '{shown}'. Run pigeon help for every command."),
    }
}

/// Explain an error code from the daemon in human mode. JSON output keeps
/// the code unchanged, as docs/lean.md promises.
pub fn explain(code: &str) -> Option<&'static str> {
    Some(match code {
        "invalid_frame" => "Pigeon's reply was cut off. Update Pigeon and try again.",
        "unknown_agent" => {
            "No agent or folder with that key. Run pigeon --json watch to see the keys."
        }
        "too_many_labels" => "Too many agents and folders are named already.",
        "no_control" => {
            "That agent's hooks don't take controls. Set them up with: pigeon watch setup claude --control"
        }
        "agent_finished" => "That agent has finished.",
        "too_many_messages" => "Five messages are already waiting for that agent.",
        "already_delivered" => "The agent already received that message.",
        "already_answered" => "That permission prompt is already answered or gone.",
        "ask_too_long" => {
            "Too long to show in full here. Read and allow it in the agent's terminal."
        }
        "no_terminal" => {
            "Pigeon doesn't know that agent's terminal. It learns it from the agent's next step."
        }
        "focus_failed" => "Couldn't show that terminal. It may be closed.",
        "no_transcript" => "Couldn't find that agent's transcript.",
        "invalid_event" | "invalid_id" | "invalid_folder" => {
            "Pigeon couldn't use that agent report. Check the setup with pigeon watch setup."
        }
        "no_provider" => {
            "No provider chosen yet. Run: pigeon board agent run codex (or another installed provider)."
        }
        "confirm_quota" => {
            "Confirm how many runs a day first. Run the same command again with --yes."
        }
        "invalid_spec" => "Your agent's design wasn't usable, so the last one stays.",
        "agent_board_failed" => "The agent board run failed. Try again.",
        "invalid_instruction" => {
            "That description is too long or has characters Pigeon can't keep. Shorten it and try again."
        }
        "unknown_metric" => "Use percent, closed, finish, prs, blocked or quiet for a lane.",
        "goal_not_found" | "unknown_goal" => {
            "No goal with that number, ID or name. Run pigeon board to see your goals."
        }
        "goal_exists" => "A goal with that name is already on your board.",
        "too_many_goals" | "too_many_items" | "board_too_large" => {
            "Your board is full. Remove a goal or item first."
        }
        "invalid_state" => "Use open, doing, done or delete for an item.",
        "file_must_be_markdown" => "A roadmap file must be a Markdown (.md) file.",
        "file_unavailable" => "Pigeon can't read that file. Check the path and try again.",
        "github_cli_missing" => "GitHub goals need the gh CLI. Install gh and sign in to it.",
        "github_timeout" | "github_failed" | "github_too_large" => {
            "Pigeon couldn't read that from GitHub. Check gh is signed in, then run pigeon board refresh."
        }
        "summaries_off" => {
            "This room doesn't take summaries from you. Share with --summary ask or allow first."
        }
        "board_unavailable" | "team_board_unavailable" | "agent_board_unavailable" => {
            "Pigeon's board files are busy or unavailable. Try again in a moment."
        }
        "unavailable" | "disconnected" => {
            "Pigeon's daemon isn't running or didn't answer. Start it with: pigeon daemon start"
        }
        "daemon_start_failed" => {
            "The daemon couldn't start. Check that PIGEON_HOME is private (0700) and try pigeon daemon start again."
        }
        "private_home_required" | "invalid_home" => {
            "Pigeon's home folder must be private to you (0700). Fix its permissions or set PIGEON_HOME to a private folder."
        }
        "provider_unavailable" => {
            "That provider isn't available. Run pigeon providers to check it's installed and signed in."
        }
        "codex_auth_file_missing" => {
            "Codex keeps its sign-in in the system keychain, which Pigeon can't use yet. Sign in with a file login (codex login) to use Codex here."
        }
        "name_required" => "Set your display name first: pigeon name NAME, or add --as NAME",
        "invalid_invite" => {
            "That invite isn't valid. Copy the whole link, or ask the host for a fresh one; each invite works once."
        }
        "room_unavailable" | "invalid_room" | "not_found" => {
            "That room isn't available. Run pigeon rooms to see your rooms."
        }
        "invalid_member" => {
            "No member with that ID here. Run pigeon members --room ROOM for exact IDs."
        }
        "unbound_room" | "invalid_binding" => {
            "No project is bound for that room. Run pigeon bind --room ROOM --provider ID --project PATH"
        }
        "unknown_ask" | "stale_ask" => {
            "That request has changed or no longer exists. Run pigeon inbox to see current requests."
        }
        "invalid_project" => "The project must be a folder you can read.",
        "too_large" => "That's too long. Messages are up to 16 lines and 4,096 bytes.",
        "too_many_members" => "This room is full.",
        "offline" => "The host is offline. Pigeon retries when they reconnect.",
        "web_assets_missing" => {
            "The browser UI isn't built. Install the desktop package, or run pnpm web from a source checkout."
        }
        "busy" => "Pigeon is busy with another request. Try again in a moment.",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_command_has_help_and_typos_suggest() {
        for c in COMMANDS {
            assert!(c.usage.starts_with(&format!("pigeon {}", c.name)));
            assert!(c.example.starts_with("pigeon "));
            assert!(
                OVERVIEW.contains(c.name),
                "{} missing from overview",
                c.name
            );
        }
        assert_eq!(suggest("membres"), Some("members"));
        assert_eq!(suggest("sned"), Some("send"));
        assert_eq!(suggest("inv"), Some("invite"));
        assert_eq!(suggest("xyzzyplugh"), None);
        assert!(topic("profile").unwrap().contains("pigeon name NAME"));
        assert!(topic("nope").is_err());
        assert!(unknown("\u{1b}[31m").contains('�'));
        assert!(OVERVIEW.contains("pigeon demo"));
    }
}
