//! Owner-only API client. Never accept an operation, daemon path or program from chat.
use pigeon_daemon::ipc;
use serde_json::{Value, json};
use std::{
    env,
    io::{self, BufRead, IsTerminal, Write},
    process::ExitCode,
    thread,
    time::Duration,
};

use super::help;

pub fn clean(s: &str) -> String {
    s.chars().map(|c| match c {
        '\n' => '↵',
        c if c.is_control() || matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}') => '�',
        c => c
    }).collect()
}

pub fn message(m: &Value) -> String {
    let who = if m["mine"] == true {
        "You"
    } else {
        m["name"].as_str().unwrap_or("?")
    };
    let label = if m["kind"] == "ask_status" {
        " · request status"
    } else if m["kind"] == "pigeon" {
        " · pigeon"
    } else {
        ""
    };
    let delivery = if m["mine"] == true && m["delivered"] == false {
        " (pending)"
    } else {
        ""
    };
    format!(
        "{}{}: {}{}",
        clean(who),
        label,
        clean(m["text"].as_str().unwrap_or("")),
        delivery
    )
}

fn print_data(data: &Value, machine: bool) -> io::Result<()> {
    let mut out = io::stdout().lock();
    if machine {
        writeln!(out, "{}", json!({"ok":true,"data":data}))?;
    } else if data.is_array() {
        for item in data.as_array().unwrap() {
            print_item(&mut out, item)?;
        }
    } else {
        print_item(&mut out, data)?;
    }
    out.flush()
}
fn print_item(out: &mut impl Write, item: &Value) -> io::Result<()> {
    if let Some(text) = item["answer"]
        .as_str()
        .filter(|_| item["question"].is_null())
    {
        writeln!(out, "{}", clean(text))
    } else if item["event"] == "message" {
        writeln!(out, "{}", message(&item["message"]))
    } else if item["text"].is_string() && item["author"].is_string() {
        writeln!(out, "{}", message(item))
    } else {
        writeln!(out, "{}", clean(&item.to_string()))
    }
}

const VALUED: &[&str] = &[
    "--limit",
    "--provider",
    "--project",
    "--request-id",
    "--session-id",
    "--room",
    "--name",
    "--target",
    "--as",
];

/// The first word that is neither an option nor an option's value.
fn command_word(args: &[String]) -> Option<&str> {
    let mut iter = args.iter().map(String::as_str);
    while let Some(arg) = iter.next() {
        if arg == "--" {
            return iter.next();
        }
        if VALUED.contains(&arg) {
            iter.next();
        } else if !arg.starts_with('-') {
            return Some(arg);
        }
    }
    None
}

fn missing_words(command: &str) -> String {
    match command {
        "daemon" => "daemon needs start, status or stop.".into(),
        "name" | "profile" => "name needs your display name, like pigeon name Mira.".into(),
        "send" => "send needs the message text. Quote it if it has spaces.".into(),
        "ask" | "query" => format!("{command} needs a question."),
        "join" => "join needs the invite link, or run it in a terminal to paste it.".into(),
        "cancel" => "cancel needs the request ID you passed with --request-id.".into(),
        "approve" | "decline" | "remove" => {
            format!("{command} takes one name or member ID. Quote names with spaces.")
        }
        "review" => "review needs a request ID and prepare, approve or decline.".into(),
        "trust" => "trust needs a member ID and on or off.".into(),
        "pause" => "pause needs on or off.".into(),
        _ => format!("{command} doesn't take those words."),
    }
}

#[derive(Debug, PartialEq)]
enum Action {
    Help,
    Topic(String),
    Version,
    Start,
    Serve,
    Web,
    Tui(String),
    Request(Value, bool),
}

fn parse(args: &[String]) -> Result<Action, String> {
    let before_text = args.iter().take_while(|a| *a != "--");
    let first = command_word(args);
    if before_text.clone().any(|a| a == "--version" || a == "-V") || args == ["version"] {
        return Ok(Action::Version);
    }
    if args.first().is_some_and(|a| a == "help") {
        return match args.get(1..).unwrap_or_default() {
            [] => Ok(Action::Help),
            [word] => help::topic(word).map(|_| Action::Topic(word.clone())),
            _ => Err(help::usage("help", "help takes one command name.")),
        };
    }
    if before_text.clone().any(|a| a == "--help" || a == "-h") {
        return Ok(match first.filter(|w| help::find(w).is_some()) {
            Some(word) => Action::Topic(word.to_owned()),
            None => Action::Help,
        });
    }
    let command = first.unwrap_or("").to_owned();
    let command = command.as_str();
    let mut words = Vec::new();
    let mut opts = serde_json::Map::new();
    let mut follow = false;
    let mut no_wait = false;
    let mut iter = args.iter().map(String::as_str);
    while let Some(arg) = iter.next() {
        match arg {
            "--" => {
                words.extend(iter);
                break;
            }
            "--follow" | "-f" if !follow => follow = true,
            "--no-wait" if !no_wait => no_wait = true,
            "--limit" | "--provider" | "--project" | "--request-id" | "--session-id" | "--room"
            | "--name" | "--target" | "--as" => {
                let key = arg[2..].replace('-', "_");
                let value = iter
                    .next()
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| help::usage(command, &format!("{arg} needs a value.")))?;
                let value = if arg == "--limit" {
                    let n = value
                        .parse::<u32>()
                        .ok()
                        .filter(|n| (1..=100).contains(n))
                        .ok_or_else(|| help::usage(command, "--limit must be 1 to 100."))?;
                    json!(n)
                } else {
                    json!(value)
                };
                if opts.insert(key, value).is_some() {
                    return Err(help::usage(command, &format!("{arg} is given twice.")));
                }
            }
            x if x.starts_with('-') => {
                return Err(help::usage(
                    command,
                    &format!(
                        "unknown option {}. Put -- before text that starts with '-'.",
                        clean(x)
                    ),
                ));
            }
            x => words.push(x),
        }
    }
    if follow && words.first() != Some(&"tail") {
        return Err(help::usage("tail", "--follow only works with tail."));
    }
    if no_wait && words.first() != Some(&"join") {
        return Err(help::usage(command, "--no-wait only works with join."));
    }
    let mut req = match words.as_slice() {
        [] if opts.is_empty() => return Ok(Action::Help),
        ["tui"] if opts.keys().all(|k| k == "room") => {
            return Ok(Action::Tui(
                opts.get("room")
                    .and_then(Value::as_str)
                    .unwrap_or("local")
                    .to_owned(),
            ));
        }
        ["web"] if opts.is_empty() => return Ok(Action::Web),
        ["daemon", "run"] if opts.is_empty() => return Ok(Action::Serve),
        ["daemon", "start"] if opts.is_empty() => return Ok(Action::Start),
        ["daemon", op @ ("status" | "stop")]
        | [
            op @ ("status" | "stop" | "providers" | "rooms" | "members" | "invite" | "tail"
            | "sessions"),
        ] => json!({"op":op}),
        ["name" | "profile", name] => json!({"op":"profile","name":name}),
        ["send", text] => json!({"op":"send","text":text}),
        [op @ ("ask" | "query"), question] => json!({"op":op,"question":question}),
        ["cancel", id] => json!({"op":"cancel","request_id":id}),
        ["join", link] => json!({"op":"join","link":link}),
        ["join"] => json!({"op":"join"}),
        [op @ ("approve" | "decline" | "remove"), member] => json!({"op":op,"member":member}),
        [op @ ("approve" | "decline")] => json!({"op":op}),
        ["bind"] => json!({"op":"ask_binding"}),
        ["settings"] => json!({"op":"ask_settings"}),
        ["inbox"] => json!({"op":"ask_inbox"}),
        ["log"] => json!({"op":"ask_log"}),
        ["review", id, d @ ("prepare" | "approve" | "decline")] => {
            json!({"op":"ask_review","request_id":id,"decision":d})
        }
        ["review", id, "approve", text] => {
            json!({"op":"ask_review","request_id":id,"decision":"approve","text":text})
        }
        ["trust", member, v @ ("on" | "off")] => {
            json!({"op":"ask_trust","member":member,"enabled":*v=="on"})
        }
        ["pause", v @ ("on" | "off")] => json!({"op":"ask_pause","paused":*v=="on"}),
        [] => return Err("give a command. Run pigeon help for the list.".into()),
        [word, ..] if help::find(word).is_none() => return Err(help::unknown(word)),
        [word, ..] => return Err(help::usage(word, &missing_words(word))),
    };
    let op = req["op"].as_str().unwrap().to_string();
    let (required, allowed): (&[&str], &[&str]) = match op.as_str() {
        "send" => (&[], &["room", "target"]),
        "tail" => (&[], &["room", "limit"]),
        "invite" => (&[], &["room", "name", "as"]),
        "join" => (&[], &["as"]),
        "approve" | "decline" | "remove" => (&[], &["room"]),
        "members" | "ask_trust" | "ask_settings" => (&["room"], &[]),
        "ask_inbox" | "ask_log" => (&[], &["room"]),
        "ask_binding" => (&["room", "provider", "project"], &[]),
        "ask" => (&["provider", "project"], &["request_id"]),
        "query" => (&["provider", "project", "session_id"], &["request_id"]),
        "sessions" => (&["provider", "project"], &[]),
        _ => (&[], &[]),
    };
    let fake = opts.get("provider").is_some_and(|p| p == "fake") && op != "ask_binding";
    if required
        .iter()
        .any(|k| !opts.contains_key(*k) && !(*k == "project" && fake))
    {
        let absent: Vec<String> = required
            .iter()
            .filter(|k| !opts.contains_key(**k) && !(**k == "project" && fake))
            .map(|k| format!("--{}", k.replace('_', "-")))
            .collect();
        return Err(help::usage(
            command,
            &format!("{command} needs {}.", absent.join(" and ")),
        ));
    }
    if opts
        .keys()
        .any(|k| !required.contains(&k.as_str()) && !allowed.contains(&k.as_str()))
    {
        let extra = opts
            .keys()
            .find(|k| !required.contains(&k.as_str()) && !allowed.contains(&k.as_str()))
            .map(|k| format!("--{}", k.replace('_', "-")))
            .unwrap_or_default();
        return Err(help::usage(
            command,
            &format!("{extra} doesn't work with {command}."),
        ));
    }
    if opts.contains_key("target") && !opts.contains_key("room") {
        return Err(help::usage("send", "--target needs --room too."));
    }
    if let Some(path) = opts.get_mut("project") {
        let canonical = std::fs::canonicalize(path.as_str().ok_or("invalid --project")?)
            .map_err(|_| "can't open the --project folder. Check the path.")?;
        if !canonical.is_dir() {
            return Err("--project must be a folder.".into());
        }
        *path = json!(
            canonical
                .to_str()
                .ok_or("the --project path isn't valid UTF-8")?
        );
    }
    req.as_object_mut().unwrap().extend(opts);
    if matches!(op.as_str(), "send" | "tail") && req["room"].is_null() {
        req["room"] = json!("local");
    }
    if no_wait {
        req["no_wait"] = json!(true);
    }
    Ok(Action::Request(req, follow))
}

pub fn ensure() -> Result<(), String> {
    ipc::ensure(&env::current_exe().map_err(|_| "cannot locate pigeon")?)
}

/// A failure to report. `ours` text is written by this program and may span
/// lines; anything else came from the daemon and is printed as one inert line.
#[derive(Debug)]
struct Fail {
    code: u8,
    text: String,
    ours: bool,
}
impl From<String> for Fail {
    fn from(text: String) -> Self {
        Self {
            code: 1,
            text,
            ours: false,
        }
    }
}
impl From<&str> for Fail {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}
fn ours(code: u8, text: String) -> Fail {
    Fail {
        code,
        text,
        ours: true,
    }
}

fn is_room_id(value: &str) -> bool {
    value == "local" || (value.len() == 32 && value.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Resolve --room given as an exact room name or a unique ID prefix. Full
/// IDs and "local" pass through untouched, so scripts keep their behaviour.
fn pick_room(rooms: &Value, wanted: &str) -> Result<String, Fail> {
    let rooms = rooms.as_array().map(Vec::as_slice).unwrap_or_default();
    let id = |r: &Value| r["id"].as_str().unwrap_or("").to_owned();
    let label = |r: &Value| {
        format!(
            "{} ({})",
            clean(r["name"].as_str().unwrap_or("?")),
            clip_id(&id(r))
        )
    };
    let named: Vec<&Value> = rooms
        .iter()
        .filter(|r| {
            r["name"]
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case(wanted))
        })
        .collect();
    let matches = if named.is_empty() && wanted.len() >= 4 {
        let prefix = wanted.to_ascii_lowercase();
        rooms
            .iter()
            .filter(|r| id(r).starts_with(&prefix))
            .collect()
    } else {
        named
    };
    match matches.as_slice() {
        [one] => Ok(id(one)),
        [] => Err(ours(
            2,
            format!(
                "no room named or starting with '{}'. Run pigeon rooms to see yours.",
                clean(wanted)
            ),
        )),
        many => Err(ours(
            2,
            format!(
                "'{}' matches more than one room: {}. Use more of the room ID.",
                clean(wanted),
                many.iter().map(|r| label(r)).collect::<Vec<_>>().join(", ")
            ),
        )),
    }
}

/// Find who `approve`, `decline` or `remove` means: a name or a member ID
/// prefix, among people waiting for (or, to remove, in) rooms you host. With
/// no name, the one person waiting anywhere is meant. Returns room, member, name.
fn pick_member(
    rooms: &Value,
    op: &str,
    room: Option<&str>,
    who: Option<&str>,
) -> Result<(String, String, String), Fail> {
    let list = if op == "remove" { "members" } else { "pending" };
    let mut found = Vec::new();
    for r in rooms.as_array().into_iter().flatten() {
        let id = r["id"].as_str().unwrap_or("");
        if r["owner"] != true || room.is_some_and(|want| want != id) {
            continue;
        }
        for m in r[list].as_array().into_iter().flatten() {
            if m["mine"] == true {
                continue;
            }
            let name = m["name"].as_str().unwrap_or("?");
            let member = m["id"].as_str().unwrap_or("");
            let fits = who.is_none_or(|w| {
                name.eq_ignore_ascii_case(w)
                    || (w.len() >= 4 && member.starts_with(&w.to_ascii_lowercase()))
            });
            if fits {
                let room_name = r["name"].as_str().unwrap_or("?").to_owned();
                found.push((id.to_owned(), member.to_owned(), name.to_owned(), room_name));
            }
        }
    }
    match found.as_slice() {
        [(room, member, name, _)] => Ok((room.clone(), member.clone(), name.clone())),
        [] if who.is_none() => Err(ours(
            1,
            "nobody is waiting to join your rooms right now.".to_string(),
        )),
        [] => Err(ours(
            2,
            format!(
                "no one called '{}' is {} a room you host. Run pigeon rooms to check.",
                clean(who.unwrap_or("")),
                if op == "remove" {
                    "in"
                } else {
                    "waiting to join"
                }
            ),
        )),
        many => Err(ours(
            2,
            format!(
                "{} people match: {}. Name one, like pigeon {op} \"{}\".",
                many.len(),
                many.iter()
                    .map(|(_, m, n, r)| format!("{} in {} ({})", clean(n), clean(r), clip_id(m)))
                    .collect::<Vec<_>>()
                    .join(", "),
                clean(&many[0].2)
            ),
        )),
    }
}

/// Ask one question on an interactive terminal; `None` when not interactive.
fn ask_line(question: &str) -> Option<String> {
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return None;
    }
    eprint!("{question}");
    io::stderr().flush().ok()?;
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line).ok()?;
    Some(line.trim().to_owned()).filter(|l| !l.is_empty())
}

/// Sharing and joining need a display name. Take `--as`, or ask once on a
/// terminal, so nobody has to run a separate command first.
fn settle_name(req: &mut Value, machine: bool) -> Result<(), Fail> {
    let given = req
        .as_object_mut()
        .and_then(|o| o.remove("as"))
        .and_then(|v| v.as_str().map(str::to_owned));
    if let Some(name) = given {
        ipc::request(&json!({"op":"profile","name":name}))?;
        return Ok(());
    }
    let status = ipc::request(&json!({"op":"status"}))?;
    if status["name"].as_str().is_some_and(|n| !n.is_empty()) {
        return Ok(());
    }
    let name = (!machine)
        .then(|| ask_line("What should people in the room call you? "))
        .flatten()
        .ok_or_else(|| {
            ours(
                1,
                "pick a display name first: add --as NAME, or run pigeon name NAME".to_string(),
            )
        })?;
    ipc::request(&json!({"op":"profile","name":name}))?;
    Ok(())
}

/// After asking to join on a terminal, wait for the host's answer.
fn wait_for_host(room: &str) -> Result<Value, Fail> {
    eprintln!("Waiting for the host to let you in. Ctrl+C stops waiting; your request stays open.");
    loop {
        thread::sleep(Duration::from_secs(1));
        let rooms = ipc::request(&json!({"op":"rooms"}))?;
        let current = rooms
            .as_array()
            .into_iter()
            .flatten()
            .find(|r| r["id"] == room)
            .cloned();
        match current {
            Some(r) if r["state"] == "pending" => continue,
            Some(r) => return Ok(r),
            None => return Err("room_unavailable".into()),
        }
    }
}

fn resolve_room(value: &str) -> Result<String, Fail> {
    if is_room_id(value) {
        return Ok(value.to_owned());
    }
    pick_room(&ipc::request(&json!({"op":"rooms"}))?, value)
}

/// Where a join stands once the host has answered.
fn joined_line(room: &Value) -> String {
    let name = clean(room["name"].as_str().unwrap_or(""));
    match room["state"].as_str() {
        Some("open") if name.is_empty() || name == "Joining…" => {
            "You're in this room. Chat with: pigeon tui".into()
        }
        Some("open") => format!("You're in {name}. Chat with: pigeon tui --room \"{name}\""),
        Some("pending") => "Still waiting for the host to let you in.".into(),
        Some("declined") => "The host turned down this request. Ask them for a new invite.".into(),
        Some("removed") => "The host removed you from this room.".into(),
        _ => "The room isn't available any more. Ask the host for a new invite.".into(),
    }
}

fn clip_id(id: &str) -> String {
    id.chars().take(8).collect()
}

fn room_line(r: &Value) -> String {
    let members = r["members"].as_array().map_or(0, Vec::len);
    let pending = r["pending"].as_array().map_or(0, Vec::len);
    let mut line = format!(
        "{}  {}  {}  {} member{}",
        clean(r["name"].as_str().unwrap_or("?")),
        clip_id(r["id"].as_str().unwrap_or("")),
        clean(r["state"].as_str().unwrap_or("?")),
        members,
        if members == 1 { "" } else { "s" }
    );
    if r["owner"] == true {
        line.push_str("  · you host");
    }
    if pending > 0 {
        line.push_str(&format!("  · {pending} waiting to join (pigeon approve)"));
    }
    line
}

/// Plain-language output for common commands. `None` keeps the generic
/// printer, which already handles messages and provider answers.
fn human(req: &Value, data: &Value) -> Option<String> {
    let op = req["op"].as_str()?;
    let list = || data.as_array().map(Vec::as_slice).unwrap_or_default();
    Some(match op {
        "status" => match data["name"].as_str() {
            Some("") | None => format!(
                "Daemon running (pid {}). No display name yet: run pigeon name NAME",
                data["pid"]
            ),
            Some(name) => format!("Daemon running (pid {}) as {}.", data["pid"], clean(name)),
        },
        "stop" => "Daemon stopping. Rooms are offline for you until it starts again.".into(),
        "profile" => format!(
            "Display name set to {}.",
            clean(data["name"].as_str().unwrap_or(""))
        ),
        "rooms" if list().is_empty() => "No shared rooms yet. Your Local room is always there.\n\
             Create one: pigeon invite\nOr join one: pigeon join"
            .into(),
        "rooms" => list().iter().map(room_line).collect::<Vec<_>>().join("\n"),
        "members" => {
            let mut out = vec![room_line(data), "Members:".into()];
            for m in data["members"].as_array().into_iter().flatten() {
                let mut tags = Vec::new();
                if m["mine"] == true {
                    tags.push("you");
                }
                if m["guest"] == true {
                    tags.push("browser guest");
                }
                if m["mine"] != true {
                    tags.push(if m["online"] == false {
                        "offline"
                    } else {
                        "online"
                    });
                }
                out.push(format!(
                    "  {} ({})  {}",
                    clean(m["name"].as_str().unwrap_or("?")),
                    tags.join(", "),
                    clean(m["id"].as_str().unwrap_or(""))
                ));
            }
            let pending = data["pending"].as_array().map_or(0, Vec::len);
            if pending > 0 {
                out.push("Waiting to join (confirm who they are before approving):".into());
                for p in data["pending"].as_array().into_iter().flatten() {
                    out.push(format!(
                        "  {}{}  {}",
                        clean(p["name"].as_str().unwrap_or("?")),
                        if p["guest"] == true { " (browser)" } else { "" },
                        clean(p["id"].as_str().unwrap_or(""))
                    ));
                }
                out.push("Let them in with: pigeon approve NAME".into());
            }
            out.join("\n")
        }
        "invite" => format!(
            "Invite for {} (works once). Send it privately to the person you want:\n\n  {}\n\n\
             They can open it in a browser, or run: pigeon join\n\
             When they ask to join, let them in with: pigeon approve",
            clean(data["room_name"].as_str().unwrap_or("your room")),
            clean(data["link"].as_str()?)
        ),
        "join" => match data["state"].as_str() {
            Some("pending") => "Asked to join. The host needs to let you in.".into(),
            _ => joined_line(data),
        },
        "approve" => format!(
            "{} is in. They can read and write in the room now.",
            clean(data["name"].as_str().unwrap_or("They"))
        ),
        "decline" => format!(
            "Declined {}.",
            clean(data["name"].as_str().unwrap_or("the request"))
        ),
        "remove" => format!(
            "Removed {}. They lose future access; copies they have stay with them.",
            clean(data["name"].as_str().unwrap_or("them"))
        ),
        "ask_binding" => format!(
            "Your pigeon will draft answers from {} using {}.",
            clean(req["project"].as_str().unwrap_or("?")),
            clean(req["provider"].as_str().unwrap_or("?"))
        ),
        "ask_settings" if data["configured"] != true => format!(
            "No project bound for this room. Auto-replies {}.\nBind one: pigeon bind --room ROOM --provider ID --project PATH",
            if data["paused"] == true {
                "paused"
            } else {
                "on"
            }
        ),
        "ask_settings" => format!(
            "Provider: {}\nProject: {}\nTrusted members: {}\nAuto-replies: {}",
            clean(data["provider"].as_str().unwrap_or("?")),
            clean(data["project"].as_str().unwrap_or("?")),
            data["trusted"].as_array().map_or(0, Vec::len),
            if data["paused"] == true {
                "paused"
            } else {
                "on"
            }
        ),
        "ask_pause" => if data["paused"] == true {
            "Automatic replies paused everywhere. Resume with: pigeon pause off"
        } else {
            "Automatic replies resumed for trusted members."
        }
        .into(),
        "ask_trust" => if req["enabled"] == true {
            "Trusted. Your pigeon may answer them automatically within provider limits."
        } else {
            "Trust removed. You'll review their questions first."
        }
        .into(),
        "ask_review" => match req["decision"].as_str() {
            Some("prepare") => {
                "Preparing a private draft. Check pigeon inbox when it's ready.".into()
            }
            Some("approve") => "Approved. The answer is published to the room.".into(),
            _ => "Declined. The asker sees that you declined.".into(),
        },
        "cancel" => "Cancelled.".into(),
        "ask_inbox" if list().is_empty() => "No requests waiting for you.".into(),
        "ask_log" if list().is_empty() => "No automatic replies yet.".into(),
        "ask_inbox" | "ask_log" => list()
            .iter()
            .map(|q| {
                format!(
                    "{}  {}  {}",
                    clean(q["request_id"].as_str().unwrap_or("?")),
                    clean(q["status"].as_str().unwrap_or("?")),
                    clean(q["question"].as_str().unwrap_or(""))
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
        "providers" => list()
            .iter()
            .map(|p| {
                let id = clean(p["id"].as_str().unwrap_or("?"));
                let version = p["version"]
                    .as_str()
                    .map(|v| format!(" {}", clean(v)))
                    .unwrap_or_default();
                let state = if p["installed"] != true {
                    "not installed".to_owned()
                } else if p["signed_in"] == false {
                    format!(
                        "installed{version}, sign in with: {}",
                        clean(p["sign_in"].as_str().unwrap_or("its own app"))
                    )
                } else if p["signed_in"].is_null() {
                    format!("installed{version}, sign-in not checked")
                } else if p["approval_only"] == true {
                    format!("ready{version}, you review each answer")
                } else {
                    format!("ready{version}")
                };
                format!("{id:<10}{state}")
            })
            .collect::<Vec<_>>()
            .join("\n"),
        "tail" if list().is_empty() => "No messages yet.".into(),
        "sessions" if list().is_empty() => "No sessions for this project.".into(),
        _ => return None,
    })
}

fn run(action: Action, machine: bool) -> Result<(), Fail> {
    let print = |v: &Value| print_data(v, machine).map_err(|_| Fail::from("output closed"));
    match action {
        Action::Help => {
            if machine {
                print(&json!({"help":help::OVERVIEW}))
            } else {
                println!("{}", help::OVERVIEW);
                Ok(())
            }
        }
        Action::Topic(word) => {
            let text = help::topic(&word).map_err(|e| ours(2, e))?;
            if machine {
                print(&json!({"help":text}))
            } else {
                println!("{text}");
                Ok(())
            }
        }
        Action::Version => {
            if machine {
                print(&json!({"version":help::VERSION}))
            } else {
                println!("pigeon {}", help::VERSION);
                Ok(())
            }
        }
        Action::Tui(room) => {
            let room = if is_room_id(&room) {
                room
            } else {
                ensure()?;
                resolve_room(&room)?
            };
            Ok(super::terminal::run(room)?)
        }
        Action::Web => {
            ensure()?;
            Ok(pigeon_daemon::web::serve()?)
        }
        Action::Serve => Ok(ipc::serve()?),
        Action::Start => {
            ensure()?;
            let req = json!({"op":"status"});
            let data = ipc::request(&req)?;
            show(&req, &data, machine)
        }
        Action::Request(mut req, follow) => {
            if req["op"] != "stop" && req["op"] != "status" {
                ensure()?;
            }
            let op = req["op"].as_str().unwrap_or("").to_owned();
            let no_wait = req
                .as_object_mut()
                .and_then(|o| o.remove("no_wait"))
                .is_some();
            if op == "join" && req["link"].is_null() {
                let link = (!machine)
                    .then(|| ask_line("Paste the invite link: "))
                    .flatten()
                    .ok_or_else(|| help::usage("join", &missing_words("join")))
                    .map_err(|e| ours(2, e))?;
                req["link"] = json!(link);
            }
            if op == "invite" || op == "join" {
                settle_name(&mut req, machine)?;
            }
            if op != "join"
                && let Some(room) = req["room"].as_str()
            {
                req["room"] = json!(resolve_room(room)?);
            }
            if matches!(op.as_str(), "approve" | "decline" | "remove") {
                let rooms = ipc::request(&json!({"op":"rooms"}))?;
                let (room, member, name) =
                    pick_member(&rooms, &op, req["room"].as_str(), req["member"].as_str())?;
                req["room"] = json!(room);
                req["member"] = json!(member);
                let mut data = ipc::request(&req)?;
                data["name"] = json!(name);
                return show(&req, &data, machine);
            }
            if op == "invite" {
                let mut data = ipc::request(&req)?;
                if let Some(room) = data["room"].as_str()
                    && let Ok(info) = ipc::request(&json!({"op":"members","room":room}))
                {
                    data["room_name"] = info["name"].clone();
                }
                return show(&req, &data, machine);
            }
            if op == "join" {
                let data = ipc::request(&req)?;
                show(&req, &data, machine)?;
                if !machine && !no_wait && data["state"] == "pending" && io::stdout().is_terminal()
                {
                    let room = data["room"].as_str().unwrap_or("").to_owned();
                    let outcome = wait_for_host(&room)?;
                    println!("{}", joined_line(&outcome));
                }
                return Ok(());
            }
            if follow {
                let mut events = ipc::subscribe(req["room"].as_str().unwrap())?;
                // Initial status is the server's subscription barrier. Read it
                // before taking the history snapshot so no message falls in between.
                let first = events.next().ok_or("subscription ended")??;
                let data = ipc::request(&req)?;
                print(&data)?;
                let seen: std::collections::HashSet<_> = data
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|m| m["id"].as_str())
                    .collect();
                for event in std::iter::once(Ok(first)).chain(events) {
                    let v = event?;
                    if v["event"] == "message"
                        && v["message"]["id"]
                            .as_str()
                            .is_some_and(|id| seen.contains(id))
                    {
                        continue;
                    }
                    print(&v)?;
                }
                Ok(())
            } else {
                let data = ipc::request(&req)?;
                show(&req, &data, machine)
            }
        }
    }
}

fn show(req: &Value, data: &Value, machine: bool) -> Result<(), Fail> {
    match human(req, data).filter(|_| !machine) {
        Some(text) => {
            let mut out = io::stdout().lock();
            writeln!(out, "{text}")
                .and_then(|_| out.flush())
                .map_err(|_| Fail::from("output closed"))
        }
        None => print_data(data, machine).map_err(|_| Fail::from("output closed")),
    }
}

pub fn main(mut args: Vec<String>) -> ExitCode {
    let machine = args
        .iter()
        .take_while(|x| *x != "--")
        .position(|s| s == "--json");
    if let Some(i) = machine {
        args.remove(i);
    }
    let machine = machine.is_some();
    let outcome = match parse(&args) {
        Ok(Action::Tui(_) | Action::Serve | Action::Web) if machine => {
            Err(ours(2, "this command is interactive".to_string()))
        }
        Ok(action) => run(action, machine),
        Err(reason) => Err(ours(2, reason)),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(fail) => {
            if machine {
                eprintln!("{}", json!({"ok":false,"error":fail.text}));
            } else if fail.ours {
                for (i, line) in fail.text.lines().enumerate() {
                    eprintln!("{}{}", if i == 0 { "pigeon: " } else { "  " }, clean(line));
                }
            } else if let Some(text) = help::explain(&fail.text) {
                eprintln!("pigeon: {text} ({})", clean(&fail.text));
            } else {
                eprintln!("pigeon: {}", clean(&fail.text));
            }
            ExitCode::from(fail.code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn req(a: &[&str]) -> Result<Action, String> {
        parse(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }
    #[test]
    fn parse_operations() {
        assert_eq!(
            req(&["send", "--", "--name"]),
            Ok(Action::Request(
                json!({"op":"send","text":"--name","room":"local"}),
                false
            ))
        );
        assert_eq!(
            req(&["send", "--room", "a", "--target", "b", "hi"]),
            Ok(Action::Request(
                json!({"op":"send","room":"a","target":"b","text":"hi"}),
                false
            ))
        );
        assert!(req(&["send", "--target", "x", "hi"]).is_err());
        assert!(req(&["send", "--room", "x", "--room", "y", "hi"]).is_err());
        assert!(req(&["tail", "--limit", "10000"]).is_err());
        assert!(req(&["review", "id", "decline", "message"]).is_err());
        assert!(req(&["bind", "--room", "abc"]).is_err());
        assert_eq!(req(&["web"]), Ok(Action::Web));
        assert!(req(&["settings"]).is_err());
        assert_eq!(
            req(&["settings", "--room", "abc"]),
            Ok(Action::Request(
                json!({"op":"ask_settings","room":"abc"}),
                false
            ))
        );
    }
    #[test]
    fn help_version_and_named_problems() {
        assert_eq!(req(&["help"]), Ok(Action::Help));
        assert_eq!(req(&["help", "send"]), Ok(Action::Topic("send".into())));
        assert_eq!(req(&["send", "--help"]), Ok(Action::Topic("send".into())));
        assert_eq!(req(&["-h"]), Ok(Action::Help));
        assert_eq!(req(&["--version"]), Ok(Action::Version));
        // Text after -- is never treated as a flag.
        assert!(matches!(
            req(&["send", "--", "--help"]),
            Ok(Action::Request(..))
        ));
        let err = req(&["members"]).unwrap_err();
        assert!(err.starts_with("members needs --room."), "{err}");
        assert!(err.contains("Usage: pigeon members --room ROOM"));
        assert!(
            req(&["send"])
                .unwrap_err()
                .contains("send needs the message text")
        );
        assert!(
            req(&["membres"])
                .unwrap_err()
                .contains("Did you mean pigeon members?")
        );
        assert!(
            req(&["tail", "--room"])
                .unwrap_err()
                .starts_with("--room needs a value.")
        );
        assert!(
            req(&["send", "--limit", "3", "hi"])
                .unwrap_err()
                .starts_with("--limit doesn't work with send.")
        );
        assert_eq!(
            command_word(&["--room".into(), "x".into(), "send".into()]),
            Some("send")
        );
    }
    #[test]
    fn sharing_and_joining_take_few_words() {
        let ok = |a: &[&str], v: Value| assert_eq!(req(a), Ok(Action::Request(v, false)));
        ok(&["join"], json!({"op":"join"}));
        ok(
            &["join", "LINK", "--as", "Jo", "--no-wait"],
            json!({"op":"join","link":"LINK","as":"Jo","no_wait":true}),
        );
        ok(
            &["invite", "--as", "Mira"],
            json!({"op":"invite","as":"Mira"}),
        );
        ok(&["approve"], json!({"op":"approve"}));
        ok(&["approve", "Jo"], json!({"op":"approve","member":"Jo"}));
        ok(
            &["decline", "--room", "Sprint", "Jo"],
            json!({"op":"decline","room":"Sprint","member":"Jo"}),
        );
        assert!(req(&["remove"]).is_err());
        assert!(req(&["send", "--no-wait", "hi"]).is_err());
        assert!(req(&["send", "--as", "Jo", "hi"]).is_err());
    }
    #[test]
    fn approve_finds_the_person_by_name_or_alone() {
        let jo = "ab".repeat(32);
        let rooms = json!([
            {"id":"r1","name":"Sprint","owner":true,"members":[{"id":"me","mine":true,"name":"Mira"}],
             "pending":[{"id":jo,"name":"Jo"}]},
            {"id":"r2","name":"Not mine","owner":false,"members":[],"pending":[{"id":"cd".repeat(32),"name":"Jo"}]},
        ]);
        let picked = pick_member(&rooms, "approve", None, None).unwrap();
        assert_eq!(picked, ("r1".into(), jo.clone(), "Jo".into()));
        assert_eq!(
            pick_member(&rooms, "approve", None, Some("jo")).unwrap().1,
            jo
        );
        assert_eq!(
            pick_member(&rooms, "decline", None, Some("abab"))
                .unwrap()
                .1,
            jo
        );
        assert!(pick_member(&rooms, "approve", Some("r2"), None).is_err());
        assert!(pick_member(&rooms, "remove", None, Some("Mira")).is_err());
        assert!(pick_member(&rooms, "approve", None, Some("Ivy")).is_err());
        let two = json!([
            {"id":"r1","name":"A","owner":true,"members":[],"pending":[{"id":"1".repeat(64),"name":"Jo"}]},
            {"id":"r2","name":"B","owner":true,"members":[],"pending":[{"id":"2".repeat(64),"name":"Jo"}]},
        ]);
        let err = pick_member(&two, "approve", None, None).unwrap_err().text;
        assert!(
            err.contains("2 people match: Jo in A (11111111), Jo in B (22222222)"),
            "{err}"
        );
        assert_eq!(
            pick_member(&two, "approve", Some("r2"), Some("Jo"))
                .unwrap()
                .0,
            "r2"
        );
    }
    #[test]
    fn rooms_resolve_by_name_or_unique_prefix() {
        let rooms = json!([
            {"id":"aaaa1111aaaa1111aaaa1111aaaa1111","name":"Sprint"},
            {"id":"aaaa2222aaaa2222aaaa2222aaaa2222","name":"Ops"},
            {"id":"bbbb1111bbbb1111bbbb1111bbbb1111","name":"ops"}
        ]);
        assert_eq!(
            pick_room(&rooms, "sprint").unwrap(),
            "aaaa1111aaaa1111aaaa1111aaaa1111"
        );
        assert_eq!(
            pick_room(&rooms, "BBBB").unwrap(),
            "bbbb1111bbbb1111bbbb1111bbbb1111"
        );
        let both = pick_room(&rooms, "Ops").unwrap_err();
        assert!(both.ours && both.code == 2 && both.text.contains("more than one room"));
        assert!(
            pick_room(&rooms, "aaaa")
                .unwrap_err()
                .text
                .contains("more than one")
        );
        assert!(
            pick_room(&rooms, "abc")
                .unwrap_err()
                .text
                .contains("no room named")
        );
        assert!(is_room_id("local") && is_room_id("aaaa1111aaaa1111aaaa1111aaaa1111"));
    }
    #[test]
    fn human_output_has_empty_states() {
        let rooms = human(&json!({"op":"rooms"}), &json!([])).unwrap();
        assert!(rooms.contains("Create one: pigeon invite\nOr join one: pigeon join"));
        let p = human(
            &json!({"op":"providers"}),
            &json!([{"id":"claude","installed":true,"signed_in":false,"sign_in":"claude auth login\u{1b}[2J"}]),
        )
        .unwrap();
        assert!(p.contains("sign in with: claude auth login") && !p.contains('\u{1b}'));
        assert!(human(&json!({"op":"send"}), &json!({})).is_none());
    }
    #[test]
    fn render_inert() {
        assert_eq!(clean("Hi\x1b[1m\u{202e}\n👋"), "Hi�[1m�↵👋");
    }
}
