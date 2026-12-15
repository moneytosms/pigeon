//! Help text, per-command usage and plain-language error hints for the CLI.

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const OVERVIEW: &str = r#"Pigeon. Chat with teammates and ask their pigeon.

Usage: pigeon [--json] COMMAND [OPTIONS]

Get started
  name NAME                      Set the display name others see
  tui [--room ROOM]              Terminal chat (F1 inside for keys)
  web                            Local browser window (desktop package)
  daemon start | status | stop   Manage your background daemon

Rooms
  rooms                          List your rooms
  invite [--name NAME]           Create a room and an invite link to send
  invite --room ROOM             Another invite for a room you host
  join [LINK]                    Ask to join (paste the link when asked)
  members --room ROOM            Members and join requests
  approve [NAME] | decline [NAME] | remove NAME

Messages
  send [--room ROOM] TEXT        Without --room, writes to your Local room
  send --room ROOM --target MEMBER_ID QUESTION   Ask a teammate's pigeon
  tail [--room ROOM] [--limit N] [--follow]

Your pigeon (answers teammates' questions)
  providers                      Installed agents and sign-in state
  bind --room ROOM --provider ID --project PATH
  settings --room ROOM           Binding, trust and pause state
  inbox | log [--room ROOM]      Requests waiting for you, or the sent log
  review REQUEST_ID prepare | decline | approve [EDITED_TEXT]
  trust --room ROOM MEMBER_ID on | off
  pause on | off                 Pause or resume trusted auto-replies

Your own agents (private)
  ask --provider ID --project PATH QUESTION
  sessions --provider ID --project PATH
  query --provider ID --project PATH --session-id ID QUESTION
  cancel REQUEST_ID              Cancel an ask or query you named with --request-id

ROOM is a room ID, a unique ID prefix or an exact room name.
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
        "pigeon daemon start | status | stop",
        "Start, check or stop your local background daemon. Other commands start it when needed; status and stop never start it.",
        "pigeon daemon status",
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
        "pigeon send [--room ROOM] [--target MEMBER_ID] TEXT",
        "Send a message. Without --room it goes to your Local room, which stays on this device. With --target, the message asks that member's pigeon; they review the draft before anything is published.",
        "pigeon send --room Sprint \"Ready to test\"",
    ),
    cmd(
        "tail",
        "pigeon tail [--room ROOM] [--limit N] [--follow]",
        "Show recent messages, oldest first. N is 1 to 100. --follow keeps printing new messages until Ctrl+C.",
        "pigeon tail --room Sprint --limit 20 --follow",
    ),
    cmd(
        "rooms",
        "pigeon rooms",
        "List your shared rooms with their state, members and join requests.",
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
        "pigeon invite [--name NAME] [--as YOUR_NAME] | pigeon invite --room ROOM",
        "Create a room and a one-use invite, or another invite for a room you host. New rooms are called \"<your name>'s room\" unless you name them. Send the link privately; you let in whoever asks with it. On a terminal you're asked for your display name if you haven't set one.",
        "pigeon invite --name Sprint",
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
        "providers",
        "pigeon providers",
        "Check which coding agents are installed and signed in. Sign in through each provider's own app; never give Pigeon a key.",
        "pigeon providers",
    ),
    cmd(
        "bind",
        "pigeon bind --room ROOM --provider ID --project PATH",
        "Choose the provider and project your pigeon uses to draft answers in a room. Use a project you're happy to answer questions about.",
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
        "Allow or stop automatic replies to one member. Trust can't override provider limits.",
        "pigeon trust --room Sprint MEMBER_ID off",
    ),
    cmd(
        "pause",
        "pigeon pause on | off",
        "Pause or resume every automatic reply, in all rooms.",
        "pigeon pause on",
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
