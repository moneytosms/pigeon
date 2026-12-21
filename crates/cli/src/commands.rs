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

/// Plain words for a version problem on a room summary or a member row.
pub fn version_note(v: &Value) -> &'static str {
    match v["compat"].as_str() {
        Some("host_outdated") => "The host's Pigeon is out of date",
        Some("update_required") => "Update Pigeon to keep syncing this room",
        _ if v["outdated"] == true => "Pigeon out of date",
        _ => "",
    }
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
    } else if let Some(room) = item["room_name"]
        .as_str()
        .filter(|_| item["text"].is_string())
    {
        writeln!(out, "#{} · {}", clean(room), message(item))
    } else if item["text"].is_string() && item["author"].is_string() {
        writeln!(out, "{}", message(item))
    } else if let Some(pins) = item["pins"]
        .as_array()
        .filter(|_| item["position"].is_null())
    {
        for pin in pins {
            if pin["message"].is_object() {
                writeln!(out, "{}", message(&pin["message"]))?;
            } else {
                let id = clean(pin["id"].as_str().unwrap_or("?"));
                writeln!(out, "{id} (message not on this device)")?;
            }
        }
        Ok(())
    } else if let Some(list) = item["channels"].as_array() {
        for c in list {
            writeln!(out, "{}", channel(c))?;
        }
        Ok(())
    } else if item["position"].is_u64() && item["general"].is_boolean() {
        writeln!(out, "{}", channel(item))
    } else if let (Some(muted), Some(name)) = (item["muted"].as_bool(), item["name"].as_str()) {
        let state = if muted {
            "muted: your pigeon won't answer here"
        } else {
            "unmuted"
        };
        writeln!(out, "#{} {state}", clean(name))
    } else {
        writeln!(out, "{}", clean(&item.to_string()))?;
        // A room summary also says in words when versions stand in the way.
        let room = version_note(item);
        if !room.is_empty() {
            writeln!(out, "{room}.")?;
        }
        let rows = [&item["members"], &item["pending"]];
        for m in rows.into_iter().filter_map(Value::as_array).flatten() {
            if !version_note(m).is_empty() {
                let name = clean(m["name"].as_str().unwrap_or("A member"));
                writeln!(
                    out,
                    "{name}'s Pigeon is out of date. Ask them to update it."
                )?;
            }
        }
        Ok(())
    }
}

/// One quiet line when the daemon knows of a newer Pigeon: a published
/// release (`release`) or a teammate's newer build (`update`, from the
/// protocol check). Never shown for an older or unparseable version.
pub fn update_hint(status: &Value) -> Option<String> {
    use pigeon_daemon::update::{newer, parse_tag};
    let mine = format!("v{}", env!("CARGO_PKG_VERSION"));
    let tag = |v: &Value| {
        v.as_str()
            .map(|s| {
                if s.starts_with('v') {
                    s.to_owned()
                } else {
                    format!("v{s}")
                }
            })
            .filter(|t| parse_tag(t).is_some())
    };
    if let Some(latest) = tag(&status["release"]["latest"]).filter(|t| newer(&mine, t)) {
        return Some(format!(
            "Pigeon {latest} is available. Run `pigeon update`."
        ));
    }
    if let Some(seen) = tag(&status["update"]["app"]).filter(|t| newer(&mine, t)) {
        return Some(format!(
            "A teammate is on Pigeon {seen}. Run `pigeon update` to stay compatible."
        ));
    }
    None
}

const VALUED: &[&str] = &[
    "--limit",
    "--provider",
    "--project",
    "--projects",
    "--request-id",
    "--session-id",
    "--room",
    "--name",
    "--target",
    "--expires",
    "--ends",
    "--confirm",
    "--reply-to",
    "--channel",
    "--category",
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

fn project_names(value: &Value) -> String {
    match value["projects"].as_array().filter(|a| !a.is_empty()) {
        Some(names) => names
            .iter()
            .filter_map(Value::as_str)
            .map(clean)
            .collect::<Vec<_>>()
            .join(", "),
        None => clean(value["project"].as_str().unwrap_or("?")),
    }
}

fn channel(c: &Value) -> String {
    let category = c["category"]
        .as_str()
        .map_or(String::new(), |l| format!(" [{}]", clean(l)));
    let archived = if c["archived"] == true {
        " (archived)"
    } else {
        ""
    };
    let muted = if c["muted"] == true { " (muted)" } else { "" };
    let mut line = format!(
        "{}. #{}{}{}{}  {}",
        c["position"],
        clean(c["name"].as_str().unwrap_or("?")),
        category,
        archived,
        muted,
        clean(c["id"].as_str().unwrap_or(""))
    );
    if let Some(topic) = c["topic"].as_str() {
        line.push_str(&format!("\n   topic: {}", clean(topic)));
    }
    for field in [
        "purpose",
        "repository",
        "workstream",
        "conventions",
        "owners",
    ] {
        if let Some(text) = c["context"][field].as_str() {
            line.push_str(&format!("\n   {field}: {}", clean(text)));
        }
    }
    if let Some(n) = c["pins"].as_array().map(Vec::len).filter(|n| *n > 0) {
        line.push_str(&format!("\n   pins: {n}"));
    }
    line
}

fn missing_words(command: &str) -> String {
    match command {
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
        "rename" => "rename needs the new room name.".into(),
        "channel" => "channel needs create, rename, archive, unarchive, move, category, topic, context, mute or unmute, then its words.".into(),
        "pin" | "unpin" => format!("{command} needs a message ID."),
        "search" => "search needs the words to look for.".into(),
        "notify" => {
            "notify takes on, off, preview on|off, agents on|off, sound on|off, mute or unmute."
                .into()
        }
        "relay" => "relay takes list, add URL, remove URL, clear or only on|off.".into(),
        "update" => "update takes no words; add --check to only look.".into(),
        "daemon" => "daemon needs start, status, stop or autostart on|off|status.".into(),
        _ => format!("{command} doesn't take those words."),
    }
}

#[derive(Debug, PartialEq)]
enum Action {
    Help,
    Update(bool),
    Topic(String),
    Version,
    Start,
    Serve,
    Web,
    Tui(String),
    Request(Value, bool),
    Autostart(&'static str),
    Board(super::board::Board, &'static str),
    Usage(super::usage::Usage),
}

/// Parse an invite lifetime such as `30m`, `2h`, `24h` or `7d` into seconds.
fn lifetime(value: &str) -> Option<u64> {
    let unit = match value.chars().last()? {
        'm' => 60,
        'h' => 60 * 60,
        'd' => 24 * 60 * 60,
        _ => return None,
    };
    let digits = &value[..value.len() - 1];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u64>().ok()?.checked_mul(unit).filter(|s| {
        (pigeon_room_wire::INVITE_MIN_SECS..=pigeon_room_wire::INVITE_MAX_SECS).contains(s)
    })
}

fn parse(args: &[String]) -> Result<Action, String> {
    if args.first().is_some_and(|a| a == "board") {
        let action = super::board::parse(&args[1..])?;
        let view = match &action {
            super::board::Board::Show { view, .. } => view,
            super::board::Board::Agent(_) => "agent",
            super::board::Board::Team { .. } => "team",
            _ => "lanes",
        };
        return Ok(Action::Board(action, view));
    }
    if args.first().is_some_and(|a| a == "usage") {
        return Ok(Action::Usage(super::usage::parse(&args[1..])?));
    }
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
    let mut check = false;
    let mut no_wait = false;
    let mut iter = args.iter().map(String::as_str);
    while let Some(arg) = iter.next() {
        match arg {
            "--" => {
                words.extend(iter);
                break;
            }
            "--follow" | "-f" if !follow => follow = true,
            "--check" if !check => check = true,
            "--no-wait" if !no_wait => no_wait = true,
            "--limit" | "--provider" | "--project" | "--projects" | "--request-id"
            | "--session-id" | "--room" | "--name" | "--target" | "--expires" | "--ends"
            | "--confirm" | "--reply-to" | "--channel" | "--category" | "--as" => {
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
                } else if arg == "--expires" {
                    json!(
                        lifetime(value)
                            .ok_or("expected --expires from 5m to 7d, like 30m, 2h or 7d")?
                    )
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
    if check && words.as_slice() != ["update"] {
        return Err("--check is only available with update".into());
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
        ["update"] if opts.is_empty() => return Ok(Action::Update(check)),
        ["daemon", "run"] if opts.is_empty() => return Ok(Action::Serve),
        ["daemon", "start"] if opts.is_empty() => return Ok(Action::Start),
        ["daemon", "autostart", mode] if opts.is_empty() => {
            return match *mode {
                "on" => Ok(Action::Autostart("on")),
                "off" => Ok(Action::Autostart("off")),
                "status" => Ok(Action::Autostart("status")),
                _ => Err("expected autostart on, off or status".into()),
            };
        }
        ["daemon", op @ ("status" | "stop")]
        | [
            op @ ("status" | "stop" | "providers" | "rooms" | "members" | "invite" | "tail"
            | "sessions" | "channels"),
        ] => json!({"op":op}),
        ["channel", "create", name] => json!({"op":"channel_create","name":name}),
        ["channel", "rename", ch, name] => {
            json!({"op":"channel_rename","channel":ch,"name":name})
        }
        ["channel", a @ ("archive" | "unarchive"), ch] => {
            json!({"op":"channel_archive","channel":ch,"archived":*a=="archive"})
        }
        ["channel", "move", ch, position] => {
            let position = position
                .parse::<u32>()
                .ok()
                .filter(|n| (1..=32).contains(n))
                .ok_or("expected position 1 to 32")?;
            json!({"op":"channel_move","channel":ch,"position":position})
        }
        ["channel", m @ ("mute" | "unmute"), ch] => {
            json!({"op":format!("channel_{m}"),"channel":ch})
        }
        ["channel", "category", ch] => json!({"op":"channel_move","channel":ch,"category":""}),
        ["channel", "topic", ch] => json!({"op":"channel_topic","channel":ch,"topic":""}),
        ["channel", "topic", ch, topic] => {
            json!({"op":"channel_topic","channel":ch,"topic":topic})
        }
        [
            "channel",
            "context",
            ch,
            field @ ("purpose" | "repository" | "workstream" | "conventions" | "owners"),
            rest @ ..,
        ] if rest.len() <= 1 => {
            let mut req = json!({"op":"channel_topic","channel":ch});
            req[*field] = json!(rest.first().copied().unwrap_or(""));
            req
        }
        [op @ ("pin" | "unpin"), message] => json!({"op":op,"message":message}),
        ["pins"] => json!({"op":"pins"}),
        ["channel", "category", ch, label] => {
            json!({"op":"channel_move","channel":ch,"category":label})
        }
        ["name" | "profile", name] => json!({"op":"profile","name":name}),
        ["send", text] => json!({"op":"send","text":text}),
        ["search", query @ ..] if !query.is_empty() => {
            json!({"op":"search","query":query.join(" ")})
        }
        [op @ ("ask" | "query"), question] => json!({"op":op,"question":question}),
        ["cancel", id] => json!({"op":"cancel","request_id":id}),
        ["join", link] => json!({"op":"join","link":link}),
        ["join"] => json!({"op":"join"}),
        [op @ ("approve" | "decline" | "remove"), member] => json!({"op":op,"member":member}),
        ["rename", name] => json!({"op":"room_rename","name":name}),
        ["extend"] => json!({"op":"room_extend"}),
        ["end"] => json!({"op":"room_end"}),
        ["leave"] => json!({"op":"room_leave"}),
        [op @ ("approve" | "decline")] => json!({"op":op}),
        ["bind"] => json!({"op":"ask_binding"}),
        ["settings"] => json!({"op":"ask_settings"}),
        ["inbox"] => json!({"op":"ask_inbox"}),
        ["read"] => json!({"op":"read"}),
        ["notify"] => json!({"op":"notify_settings"}),
        ["notify", v @ ("on" | "off")] => json!({"op":"notify_settings","enabled":*v=="on"}),
        ["notify", "preview", v @ ("on" | "off")] => {
            json!({"op":"notify_settings","preview":*v=="on"})
        }
        ["notify", "agents", v @ ("on" | "off")] => {
            json!({"op":"notify_settings","agents":*v=="on"})
        }
        ["notify", "sound", v @ ("on" | "off")] => {
            json!({"op":"notify_settings","sound":*v=="on"})
        }
        ["notify", v @ ("mute" | "unmute")] => {
            json!({"op":"notify_settings","muted":*v=="mute"})
        }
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
        ["clear"] => json!({"op":"ask_clear"}),
        ["relay"] | ["relay", "list"] => json!({"op":"relays"}),
        ["relay", change @ ("add" | "remove"), url] => json!({"op":"relays_set",*change:url}),
        ["relay", "clear"] => json!({"op":"relays_set","relays":[]}),
        ["relay", "only", v @ ("on" | "off")] => {
            json!({"op":"relays_set","relay_only":*v=="on"})
        }
        ["autonomy"] => json!({"op":"autonomy_get"}),
        ["autonomy", level @ ("ask" | "draft" | "auto")] => {
            json!({"op":"autonomy_set","level":level})
        }
        ["autonomy", "rules", rules] => {
            let rules: Value = serde_json::from_str(rules).map_err(|_| "rules must be JSON")?;
            json!({"op":"autonomy_set","rules":rules})
        }
        // Turning a provider on is the owner's explicit acceptance.
        ["autonomy", "provider", id, v @ ("on" | "off")] => {
            json!({"op":"autonomy_provider","provider":id,"enabled":*v=="on","accept":*v=="on"})
        }
        [] => return Err("give a command. Run pigeon help for the list.".into()),
        [word, ..] if help::find(word).is_none() => return Err(help::unknown(word)),
        [word, ..] => return Err(help::usage(word, &missing_words(word))),
    };
    let op = req["op"].as_str().unwrap().to_string();
    let (required, allowed): (&[&str], &[&str]) = match op.as_str() {
        "send" => (&[], &["room", "target", "reply_to", "channel"]),
        "tail" => (&[], &["room", "limit", "channel"]),
        "search" => (&[], &["room", "limit"]),
        "channel_mute" | "channel_unmute" => (&["room"], &[]),
        "channels" | "channel_rename" | "channel_archive" | "channel_move" | "channel_topic" => {
            (&["room"], &[])
        }
        "pin" | "unpin" | "pins" => (&["room"], &["channel"]),
        "channel_create" => (&["room"], &["category"]),
        "invite" => (&[], &["room", "name", "expires", "ends", "as"]),
        "join" => (&[], &["as"]),
        "room_rename" => (&["room"], &[]),
        "room_extend" => (&["room", "ends"], &[]),
        "room_end" | "room_leave" => (&["room", "confirm"], &[]),
        "approve" | "decline" | "remove" => (&[], &["room"]),
        "members" | "ask_trust" | "ask_settings" | "read" | "ask_clear" => (&["room"], &[]),
        "ask_inbox" | "ask_log" | "ask_pause" | "autonomy_get" => (&[], &["room"]),
        "autonomy_set" => (&["room"], &[]),
        "notify_settings" if req.get("muted").is_some() => (&["room"], &[]),
        "ask_binding" if opts.contains_key("projects") => (&["room", "provider", "projects"], &[]),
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
    if op == "search"
        && opts
            .get("limit")
            .and_then(Value::as_u64)
            .is_some_and(|n| n > 50)
    {
        return Err("expected limit 1 to 50 for search".into());
    }
    if opts.contains_key("target") && !opts.contains_key("room") {
        return Err(help::usage("send", "--target needs --room too."));
    }
    if opts.contains_key("ends") && opts.contains_key("room") && op == "invite" {
        return Err("--ends applies to a new room; use extend for an existing one".into());
    }
    if let Some(ends) = opts.get("ends")
        && !matches!(ends.as_str(), Some("24h" | "48h" | "7d" | "none"))
    {
        return Err("expected --ends 24h, 48h, 7d or none".into());
    }
    // Ending or leaving deletes this device's copy, so repeat the room ID.
    if let Some(confirm) = opts.remove("confirm")
        && opts.get("room") != Some(&confirm)
    {
        return Err("--confirm must repeat the room ID; nothing changed".into());
    }
    if opts.contains_key("reply_to") && !opts.contains_key("room") {
        return Err("--reply-to requires --room".into());
    }
    if opts.contains_key("channel") && !opts.contains_key("room") {
        return Err("--channel requires --room".into());
    }
    if let Some(list) = opts.get_mut("projects") {
        let names: Vec<_> = list
            .as_str()
            .ok_or("invalid --projects")?
            .split(',')
            .map(str::trim)
            .collect();
        if names.iter().any(|s| s.is_empty()) {
            return Err("Choose comma-separated project names.".into());
        }
        *list = json!(names);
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
pub(super) struct Fail {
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

pub(super) fn resolve_room(value: &str) -> Result<String, Fail> {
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
    if let Some(n) = r["unread"].as_u64().filter(|n| *n > 0) {
        line.push_str(&format!("  · {n} unread"));
    }
    if let Some(n) = r["mentions"].as_u64().filter(|n| *n > 0) {
        line.push_str(&format!("  · {n} mention{}", if n == 1 { "" } else { "s" }));
    }
    if let Some(ends) = r["ends"].as_u64() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let hours = ends.saturating_sub(now).div_ceil(3600);
        line.push_str(&match hours {
            0 => "  · ending now".to_owned(),
            1..=47 => format!("  · ends in {hours}h"),
            _ => format!("  · ends in {}d", hours.div_ceil(24)),
        });
    }
    let note = version_note(r);
    if !note.is_empty() {
        line.push_str(&format!("  · {note}"));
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
                if !version_note(m).is_empty() {
                    out.push("    Their Pigeon is out of date. Ask them to update it.".into());
                }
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
        "invite" => {
            let expiry = data["expires_at"].as_u64().map_or(String::new(), |at| {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                let mins = at.saturating_sub(now).div_ceil(60);
                match mins {
                    0..=119 => format!(", expires in {mins} minutes"),
                    120..=2879 => format!(", expires in {} hours", mins.div_ceil(60)),
                    _ => format!(", expires in {} days", mins.div_ceil(1440)),
                }
            });
            format!(
                "Invite for {} (works once{expiry}). Send it privately to the person you want:\n\n  {}\n\n\
                 They can open it in a browser, or run: pigeon join\n\
                 When they ask to join, let them in with: pigeon approve",
                clean(data["room_name"].as_str().unwrap_or("your room")),
                clean(data["link"].as_str()?)
            )
        }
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
            project_names(req),
            clean(req["provider"].as_str().unwrap_or("?"))
        ),
        "ask_settings" if data["configured"] != true => format!(
            "No project bound for this room. Auto-replies {}.\nBind one: pigeon bind --room ROOM --provider ID --project PATH",
            if data["paused"] == true || data["room_paused"] == true {
                "paused"
            } else {
                "on"
            }
        ),
        "ask_settings" => format!(
            "Provider: {}\nProject: {}\nTrusted members: {}\nAuto-replies: {}",
            clean(data["provider"].as_str().unwrap_or("?")),
            project_names(data),
            data["trusted"].as_array().map_or(0, Vec::len),
            if data["paused"] == true || data["room_paused"] == true {
                "paused"
            } else {
                "on"
            }
        ),
        "ask_pause" if req["room"].is_string() => if req["paused"] == true {
            "Automatic replies paused in this room. Resume with: pigeon pause --room ROOM off"
        } else {
            "Automatic replies resumed in this room, unless they are paused everywhere."
        }
        .into(),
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
        "search" if list().is_empty() => "No matches.".into(),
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
        Action::Update(check) => Ok(update(check, machine)?),
        Action::Web => {
            ensure()?;
            Ok(pigeon_daemon::web::serve()?)
        }
        Action::Serve => Ok(ipc::serve()?),
        Action::Autostart(mode) => {
            use pigeon_daemon::autostart as auto;
            let plan = auto::plan(auto::platform()?, &auto::Env::current()?)?;
            let result = match mode {
                "on" => auto::enable(&plan)?,
                "off" => auto::disable(&plan)?,
                _ => auto::status(&plan)?,
            };
            if machine {
                return print(&result);
            }
            let file = clean(result["file"].as_str().unwrap_or(""));
            match (mode, result["enabled"] == true, result["current"] == true) {
                ("on", ..) => println!(
                    "Pigeon will start when you log in ({file}). Run `pigeon daemon start` to start it now."
                ),
                ("off", ..) => println!(
                    "Pigeon won't start at login any more. A running daemon keeps running until `pigeon daemon stop`."
                ),
                (_, true, true) => println!("Autostart is on ({file})."),
                (_, true, false) => println!(
                    "Autostart is on, but it runs a different pigeon binary or home ({file}). Run `pigeon daemon autostart on` to point it here."
                ),
                _ => println!("Autostart is off."),
            }
            Ok(())
        }
        Action::Board(super::board::Board::Help, _) if !machine => {
            println!("{}", super::board::HELP);
            Ok(())
        }
        Action::Board(action, view) => {
            let data = super::board::run(action)?;
            if machine || data.get("help").is_some() {
                print(&data)
            } else {
                print!("{}", super::board::render(&data, view));
                Ok(())
            }
        }
        Action::Usage(super::usage::Usage::Help) if !machine => {
            println!("{}", super::usage::HELP);
            Ok(())
        }
        Action::Usage(action) => {
            let data = super::usage::run(action)?;
            if machine || data.get("help").is_some() {
                print(&data)
            } else {
                print!("{}", super::usage::render(&data));
                Ok(())
            }
        }
        Action::Start => {
            ensure()?;
            let req = json!({"op":"status"});
            let data = ipc::request(&req)?;
            hint(&data, machine);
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
                // The room stream carries every channel; keep only the one asked for.
                let channel = match req["channel"].as_str() {
                    Some(key) => Some(resolve_channel(req["room"].as_str().unwrap(), key)?),
                    None => None,
                };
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
                    if let Some(id) = &channel
                        && v["message"].is_object()
                        && v["message"]["channel"] != id.as_str()
                    {
                        continue;
                    }
                    print(&v)?;
                }
                Ok(())
            } else {
                let data = ipc::request(&req)?;
                if req["op"] == "status" {
                    hint(&data, machine);
                }
                show(&req, &data, machine)
            }
        }
    }
}

fn hint(status: &Value, machine: bool) {
    if !machine && let Some(line) = update_hint(status) {
        eprintln!("{line}");
    }
}

/// Upgrade the install.py-managed copy that holds this binary, using the
/// installer embedded in it. Restarts the daemon if it was running.
fn update(check: bool, machine: bool) -> Result<(), String> {
    use pigeon_daemon::update::{managed, newer, run_installer};
    use std::time::Duration;
    let exe = env::current_exe().map_err(|_| "cannot locate pigeon")?;
    let home = env::home_dir().ok_or("cannot locate your home directory")?;
    let (root, current) = managed(&exe, &home).ok_or(
        "pigeon update only updates copies installed with install.py. Update this one the way you installed it.",
    )?;
    let current = current.unwrap_or_else(|| "a local build".into());
    if check {
        let latest =
            run_installer(&["check"], true, Duration::from_secs(90)).map_err(|e| clean(&e))?;
        let latest = latest.trim();
        let available = newer(&current, latest);
        return if machine {
            print_data(
                &json!({"current":current,"latest":latest,"available":available}),
                true,
            )
            .map_err(|_| "output closed".into())
        } else {
            match available {
                true => println!(
                    "Pigeon {latest} is available (you have {current}). Run `pigeon update`."
                ),
                false => println!("Pigeon {current} is up to date."),
            }
            Ok(())
        };
    }
    let running = ipc::request(&json!({"op":"status"})).is_ok();
    let out = run_installer(&["upgrade"], machine, Duration::from_secs(15 * 60)).map_err(|e| {
        match machine {
            // The installer already printed its reason in human mode.
            true => clean(&e),
            false => "update failed; your current version is unchanged".into(),
        }
    })?;
    let updated = !out.contains("already up to date");
    if running {
        let pigeon = home.join(".local/bin/pigeon");
        let restarted = std::process::Command::new(&pigeon)
            .args(["--json", "daemon", "start"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !restarted && !machine {
            eprintln!("Run `pigeon daemon start` to bring rooms back online.");
        }
    }
    let desktop =
        std::fs::read_to_string(root.join(".pigeon-install")).is_ok_and(|f| f.trim() == "desktop");
    if machine {
        print_data(
            &json!({"updated":updated,"restart_desktop":updated && desktop}),
            true,
        )
        .map_err(|_| "output closed".into())
    } else {
        if updated && desktop {
            println!("Restart the Pigeon desktop app to use the new version.");
        }
        Ok(())
    }
}

fn resolve_channel(room: &str, key: &str) -> Result<String, String> {
    let list = ipc::request(&json!({"op":"channels","room":room}))?;
    let name = key.strip_prefix('#').unwrap_or(key).to_lowercase();
    let rows = list["channels"].as_array().ok_or("room_unavailable")?;
    rows.iter()
        .find(|c| c["id"] == key)
        .or_else(|| {
            rows.iter()
                .find(|c| c["name"].as_str().map(str::to_lowercase) == Some(name.clone()))
        })
        .and_then(|c| c["id"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| "unknown_channel".to_string())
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
    if args.first().is_some_and(|a| a == "watch") {
        return super::watch::main(&args[1..], machine);
    }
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
                eprintln!("pigeon: {text}");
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
    fn update_hint_is_quiet_unless_newer() {
        let next = format!(
            "v{}.0.0",
            env!("CARGO_PKG_VERSION")
                .split('.')
                .next()
                .unwrap()
                .parse::<u64>()
                .unwrap()
                + 1
        );
        let mine = format!("v{}", env!("CARGO_PKG_VERSION"));
        assert!(update_hint(&json!({"name":"a"})).is_none());
        assert!(update_hint(&json!({"release":{"latest":mine}})).is_none());
        assert!(update_hint(&json!({"release":{"latest":"v0.0.1"}})).is_none());
        assert!(update_hint(&json!({"release":{"latest":"v9.9.9\u{1b}[2J"}})).is_none());
        assert!(
            update_hint(&json!({"release":{"latest":next}}))
                .unwrap()
                .contains(&next)
        );
        let peer = update_hint(&json!({"update":{"app":next[1..].to_string()}})).unwrap();
        assert!(peer.contains("teammate") && peer.contains(&next));
    }
    #[test]
    fn parse_operations() {
        assert_eq!(
            req(&[
                "bind",
                "--room",
                "Sprint",
                "--provider",
                "codex",
                "--projects",
                "API, Web UI"
            ]),
            Ok(Action::Request(
                json!({"op":"ask_binding","room":"Sprint","provider":"codex","projects":["API","Web UI"]}),
                false
            ))
        );
        assert!(
            req(&[
                "bind",
                "--room",
                "Sprint",
                "--provider",
                "codex",
                "--projects",
                "API",
                "--project",
                "."
            ])
            .is_err()
        );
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
        assert_eq!(
            req(&["send", "--room", "a", "--reply-to", "q", "same here"]),
            Ok(Action::Request(
                json!({"op":"send","room":"a","reply_to":"q","text":"same here"}),
                false
            ))
        );
        assert!(req(&["send", "--reply-to", "q", "hi"]).is_err());
        assert!(req(&["tail", "--room", "a", "--reply-to", "q"]).is_err());
        assert_eq!(
            req(&["send", "--room", "a", "--channel", "#frontend", "hi"]),
            Ok(Action::Request(
                json!({"op":"send","room":"a","channel":"#frontend","text":"hi"}),
                false
            ))
        );
        assert!(req(&["send", "--channel", "frontend", "hi"]).is_err());
        assert_eq!(
            req(&["tail", "--room", "a", "--channel", "ops", "-f"]),
            Ok(Action::Request(
                json!({"op":"tail","room":"a","channel":"ops"}),
                true
            ))
        );
        assert_eq!(
            req(&[
                "channel",
                "create",
                "--room",
                "a",
                "--category",
                "Build",
                "web"
            ]),
            Ok(Action::Request(
                json!({"op":"channel_create","room":"a","name":"web","category":"Build"}),
                false
            ))
        );
        assert_eq!(
            req(&["channel", "unarchive", "--room", "a", "web"]),
            Ok(Action::Request(
                json!({"op":"channel_archive","room":"a","channel":"web","archived":false}),
                false
            ))
        );
        assert_eq!(
            req(&["channel", "move", "--room", "a", "web", "2"]),
            Ok(Action::Request(
                json!({"op":"channel_move","room":"a","channel":"web","position":2}),
                false
            ))
        );
        assert_eq!(
            req(&["channel", "category", "--room", "a", "web"]),
            Ok(Action::Request(
                json!({"op":"channel_move","room":"a","channel":"web","category":""}),
                false
            ))
        );
        assert_eq!(
            req(&["channel", "mute", "--room", "a", "#web"]),
            Ok(Action::Request(
                json!({"op":"channel_mute","room":"a","channel":"#web"}),
                false
            ))
        );
        assert_eq!(
            req(&["channel", "unmute", "--room", "a", "web"]),
            Ok(Action::Request(
                json!({"op":"channel_unmute","room":"a","channel":"web"}),
                false
            ))
        );
        assert!(req(&["channel", "mute", "web"]).is_err());
        assert!(req(&["channel", "mute", "--room", "a"]).is_err());
        assert!(req(&["channel", "mute", "--room", "a", "web", "extra"]).is_err());
        assert!(req(&["channel", "move", "--room", "a", "web", "0"]).is_err());
        assert!(req(&["channel", "create", "web"]).is_err());
        assert!(
            req(&[
                "channel",
                "rename",
                "--room",
                "a",
                "--category",
                "x",
                "web",
                "w"
            ])
            .is_err()
        );
        assert!(req(&["channels", "--room", "a", "--channel", "web"]).is_err());
        assert_eq!(
            req(&["channel", "topic", "--room", "a", "web", "Login work"]),
            Ok(Action::Request(
                json!({"op":"channel_topic","room":"a","channel":"web","topic":"Login work"}),
                false
            ))
        );
        assert_eq!(
            req(&["channel", "context", "--room", "a", "web", "owners", "Ada"]),
            Ok(Action::Request(
                json!({"op":"channel_topic","room":"a","channel":"web","owners":"Ada"}),
                false
            ))
        );
        assert_eq!(
            req(&["channel", "context", "--room", "a", "web", "purpose"]),
            Ok(Action::Request(
                json!({"op":"channel_topic","room":"a","channel":"web","purpose":""}),
                false
            ))
        );
        assert!(req(&["channel", "context", "--room", "a", "web", "prompt", "x"]).is_err());
        assert_eq!(
            req(&["pin", "--room", "a", "--channel", "web", "m1"]),
            Ok(Action::Request(
                json!({"op":"pin","room":"a","channel":"web","message":"m1"}),
                false
            ))
        );
        assert_eq!(
            req(&["pins", "--room", "a"]),
            Ok(Action::Request(json!({"op":"pins","room":"a"}), false))
        );
        assert!(req(&["unpin", "m1"]).is_err());
        assert!(req(&["send", "--room", "x", "--room", "y", "hi"]).is_err());
        assert!(req(&["tail", "--limit", "10000"]).is_err());
        assert!(req(&["review", "id", "decline", "message"]).is_err());
        assert!(req(&["bind", "--room", "abc"]).is_err());
        assert_eq!(req(&["web"]), Ok(Action::Web));
        assert_eq!(req(&["update"]), Ok(Action::Update(false)));
        assert_eq!(req(&["update", "--check"]), Ok(Action::Update(true)));
        assert!(req(&["update", "--check", "--check"]).is_err());
        assert!(req(&["update", "--room", "x"]).is_err());
        assert!(req(&["status", "--check"]).is_err());
        assert!(req(&["read"]).is_err());
        assert_eq!(
            req(&["notify", "mute", "--room", "abc"]),
            Ok(Action::Request(
                json!({"op":"notify_settings","muted":true,"room":"abc"}),
                false
            ))
        );
        assert!(req(&["notify", "mute"]).is_err());
        assert!(req(&["notify", "on", "--room", "abc"]).is_err());
        assert_eq!(
            req(&["notify", "preview", "off"]),
            Ok(Action::Request(
                json!({"op":"notify_settings","preview":false}),
                false
            ))
        );
        assert_eq!(
            req(&["search", "--room", "abc", "--limit", "5", "lunch", "friday"]),
            Ok(Action::Request(
                json!({"op":"search","query":"lunch friday","room":"abc","limit":5}),
                false
            ))
        );
        assert_eq!(
            req(&["read", "--room", "abc"]),
            Ok(Action::Request(json!({"op":"read","room":"abc"}), false))
        );
        assert_eq!(
            req(&["search", "--", "-rf"]),
            Ok(Action::Request(json!({"op":"search","query":"-rf"}), false))
        );
        assert!(req(&["search"]).is_err());
        assert!(req(&["search", "--limit", "51", "x"]).is_err());
        assert!(req(&["search", "--target", "m", "x"]).is_err());
        assert_eq!(
            req(&["daemon", "autostart", "on"]),
            Ok(Action::Autostart("on"))
        );
        assert_eq!(
            req(&["daemon", "autostart", "status"]),
            Ok(Action::Autostart("status"))
        );
        assert!(req(&["daemon", "autostart"]).is_err());
        assert!(req(&["daemon", "autostart", "yes"]).is_err());
        assert!(req(&["daemon", "autostart", "on", "--room", "x"]).is_err());
        assert!(req(&["settings"]).is_err());
        assert_eq!(
            req(&["invite", "--name", "Sprint", "--ends", "48h"]),
            Ok(Action::Request(
                json!({"op":"invite","name":"Sprint","ends":"48h"}),
                false
            ))
        );
        assert!(req(&["invite", "--ends", "1h"]).is_err());
        assert!(req(&["invite", "--room", "abc", "--ends", "24h"]).is_err());
        assert_eq!(
            req(&["extend", "--room", "abc", "--ends", "7d"]),
            Ok(Action::Request(
                json!({"op":"room_extend","room":"abc","ends":"7d"}),
                false
            ))
        );
        assert!(req(&["extend", "--room", "abc"]).is_err());
        assert_eq!(
            req(&["rename", "--room", "abc", "Release"]),
            Ok(Action::Request(
                json!({"op":"room_rename","room":"abc","name":"Release"}),
                false
            ))
        );
        for op in ["end", "leave"] {
            assert!(req(&[op, "--room", "abc"]).is_err());
            assert!(req(&[op, "--room", "abc", "--confirm", "abd"]).is_err());
            assert_eq!(
                req(&[op, "--room", "abc", "--confirm", "abc"]),
                Ok(Action::Request(
                    json!({"op":format!("room_{op}"),"room":"abc"}),
                    false
                ))
            );
        }
        assert!(req(&["send", "--confirm", "x", "hi"]).is_err());
        assert_eq!(
            req(&["settings", "--room", "abc"]),
            Ok(Action::Request(
                json!({"op":"ask_settings","room":"abc"}),
                false
            ))
        );
    }
    #[test]
    fn invite_lifetime() {
        assert_eq!(
            req(&["invite", "--name", "Sprint", "--expires", "2h"]),
            Ok(Action::Request(
                json!({"op":"invite","name":"Sprint","expires":7200}),
                false
            ))
        );
        assert_eq!(lifetime("30m"), Some(1800));
        assert_eq!(lifetime("5m"), Some(300));
        assert_eq!(lifetime("24h"), Some(86400));
        assert_eq!(lifetime("7d"), Some(604_800));
        for bad in [
            "4m",
            "8d",
            "169h",
            "0m",
            "m",
            "2",
            "2s",
            "-1h",
            "+2h",
            "1.5h",
            "99999999999999999999d",
        ] {
            assert_eq!(lifetime(bad), None, "{bad}");
        }
        assert!(req(&["invite", "--expires", "30d"]).is_err());
        assert!(req(&["send", "--expires", "2h", "hi"]).is_err());
    }
    #[test]
    fn parse_room_pause_and_clear() {
        assert_eq!(
            req(&["pause", "on"]),
            Ok(Action::Request(
                json!({"op":"ask_pause","paused":true}),
                false
            ))
        );
        assert_eq!(
            req(&["pause", "--room", "abc", "off"]),
            Ok(Action::Request(
                json!({"op":"ask_pause","paused":false,"room":"abc"}),
                false
            ))
        );
        assert_eq!(
            req(&["clear", "--room", "abc"]),
            Ok(Action::Request(
                json!({"op":"ask_clear","room":"abc"}),
                false
            ))
        );
        assert!(req(&["clear"]).is_err());
        assert!(req(&["clear", "--room", "abc", "now"]).is_err());
        assert!(req(&["pause", "--room", "abc"]).is_err());
        assert!(req(&["pause", "--limit", "5", "on"]).is_err());
        assert!(req(&["clear", "--room", "abc", "--name", "x"]).is_err());
    }
    #[test]
    fn render_muted_channels() {
        let render = |v: Value| {
            let mut out = Vec::new();
            print_item(&mut out, &v).unwrap();
            String::from_utf8(out).unwrap()
        };
        let list = json!({"room":"r","channels":[
            {"id":"g","name":"general","category":null,"archived":false,"general":true,"position":1,"muted":false},
            {"id":"w","name":"web","category":"Build","archived":false,"general":false,"position":2,"muted":true}]});
        assert_eq!(render(list), "1. #general  g\n2. #web [Build] (muted)  w\n");
        assert_eq!(
            render(json!({"room":"r","channel":"w","name":"web","muted":true})),
            "#web muted: your pigeon won't answer here\n"
        );
        assert_eq!(
            render(json!({"room":"r","channel":"w","name":"w\u{1b}eb","muted":false})),
            "#w\u{fffd}eb unmuted\n"
        );
    }
    #[test]
    fn parse_relay_commands() {
        let r = |a: &[&str]| match req(a) {
            Ok(Action::Request(v, false)) => v,
            other => panic!("{other:?}"),
        };
        assert_eq!(r(&["relay"]), json!({"op":"relays"}));
        assert_eq!(r(&["relay", "list"]), json!({"op":"relays"}));
        assert_eq!(
            r(&["relay", "add", "https://relay.example.org"]),
            json!({"op":"relays_set","add":"https://relay.example.org"})
        );
        assert_eq!(
            r(&["relay", "remove", "https://relay.example.org"]),
            json!({"op":"relays_set","remove":"https://relay.example.org"})
        );
        assert_eq!(
            r(&["relay", "clear"]),
            json!({"op":"relays_set","relays":[]})
        );
        assert_eq!(
            r(&["relay", "only", "off"]),
            json!({"op":"relays_set","relay_only":false})
        );
        assert!(req(&["relay", "only", "maybe"]).is_err());
        assert!(req(&["relay", "add"]).is_err());
        assert!(req(&["relay", "add", "--room", "x", "https://a.example"]).is_err());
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
    fn autonomy_commands() {
        assert_eq!(
            req(&["autonomy", "--room", "abc", "draft"]),
            Ok(Action::Request(
                json!({"op":"autonomy_set","level":"draft","room":"abc"}),
                false
            ))
        );
        assert!(req(&["autonomy", "draft"]).is_err());
        assert!(req(&["autonomy", "--room", "abc", "yolo"]).is_err());
        assert!(req(&["autonomy", "--room", "abc", "rules", "not json"]).is_err());
        assert_eq!(
            req(&["autonomy", "provider", "codex", "on"]),
            Ok(Action::Request(
                json!({"op":"autonomy_provider","provider":"codex","enabled":true,"accept":true}),
                false
            ))
        );
    }
    #[test]
    fn render_inert() {
        assert_eq!(clean("Hi\x1b[1m\u{202e}\n👋"), "Hi�[1m�↵👋");
    }
    #[test]
    fn version_problems_read_as_words() {
        let mut out = Vec::new();
        let room = json!({"name":"Sprint","state":"open","compat":"update_required",
            "members":[{"name":"Ada\u{202e}","outdated":true},{"name":"Bo"}],"pending":[]});
        print_item(&mut out, &room).unwrap();
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<_> = text.lines().skip(1).collect();
        assert_eq!(
            lines,
            [
                "Update Pigeon to keep syncing this room.",
                "Ada�'s Pigeon is out of date. Ask them to update it."
            ]
        );
        let mut out = Vec::new();
        print_item(
            &mut out,
            &json!({"name":"Sprint","state":"open","members":[]}),
        )
        .unwrap();
        assert_eq!(String::from_utf8(out).unwrap().lines().count(), 1);
    }
}
