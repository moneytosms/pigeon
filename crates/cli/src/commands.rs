//! Owner-only API client. Never accept an operation, daemon path or program from chat.
use pigeon_daemon::ipc;
use serde_json::{Value, json};
use std::{
    env,
    io::{self, Write},
    process::ExitCode,
};

const HELP: &str = r#"pigeon [--json] COMMAND

  daemon start | status | stop       Manage your local daemon
  daemon autostart on | off | status Start the daemon when you log in (opt-in)
  tui [--room ID]                    Terminal chat (F1 for keyboard help)
  web                                Open the local browser UI (desktop package)
  name NAME                          Set your public display name
  send [--room ID] [--channel CH] TEXT   Default: local room, #general
  tail [--room ID] [--channel CH] [--limit N] [--follow]
  providers                          Check installed providers
  ask --provider ID --project PATH QUESTION
  sessions --provider ID --project PATH
  query --provider ID --project PATH --session-id ID QUESTION
  cancel REQUEST_ID                  Cancel your own request
  search [--room ID] [--limit N] WORDS
                                     Find messages with every word, newest first
  rooms | members --room ID          Rooms with unread and mention counts
  read --room ID                     Mark a room read on this device
  notify [on|off]                    Mention and request notifications
  notify preview on|off              Show message text in notifications
  notify mute|unmute --room ID       Silence one room's notifications
  invite [--room ID] [--name NAME] [--expires 30m|2h|24h|7d]
                                     Create a room or another one-use link;
                                     it expires after 24h unless set (5m to 7d)
         [--ends 24h|48h|7d|none]    New rooms only; default none (host ends it)
  rename --room ID NAME              Host: rename the room for everyone
  extend --room ID --ends 24h|48h|7d|none   Host: push back a scheduled end
  end --room ID --confirm ID         Host: end the room now; final, deletes it
  leave --room ID --confirm ID       Leave a room and delete your copy
  join LINK                          Request access; wait for host approval
  approve | decline | remove --room ID MEMBER_ID
  send --room ID --target MEMBER_ID QUESTION
  send --room ID --reply-to MESSAGE_ID TEXT
  channels --room ID                 List channels in display order
  channel create --room ID [--category LABEL] NAME   Host only
  channel rename --room ID CH NAME | archive|unarchive --room ID CH
  channel move --room ID CH POSITION | category --room ID CH [LABEL]
  channel topic --room ID CH [TOPIC] Host only; no TOPIC clears it
  channel context --room ID CH FIELD [TEXT]   purpose|repository|workstream|
                                     conventions|owners; no TEXT clears it
  pin | unpin --room ID [--channel CH] MESSAGE_ID   Host only
  pins --room ID [--channel CH]      Pinned messages, oldest pin first
  channel mute|unmute --room ID CH   Your pigeon stops answering in CH (local only)
  bind --room ID --provider ID --project PATH
  settings --room ID                 Show binding, trust and pause state
  inbox | log [--room ID]            Private requests or sent log
  review REQUEST_ID prepare|decline | review REQUEST_ID approve [EDITED_TEXT]
  trust --room ID MEMBER_ID on|off
  pause [--room ID] on|off           Pause or resume auto-replies (all or one room)
  clear --room ID                    Drop a room's binding, trust, requests and log
  update [--check]                   Install the newest release (install.py installs)
  relay [list]                       Your relays, relay-only and live endpoint
  relay add|remove HTTPS_URL         Use your own Iroh relay (up to 4)
  relay clear                        Return to the built-in relays
  relay only on|off                  Hide direct addresses (default on)

Use -- before text starting with '-'. --request-id ID names an ask/query.
CH is a channel ID or name (#general, frontend). Only the host edits channels.
Topics and context are shown to members as text; agents never take them as
instructions, and they grant no access.
See docs/lean.md for JSON and exit codes. Legacy offline sample: pigeon demo."#;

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

#[derive(Debug, PartialEq)]
enum Action {
    Help,
    Update(bool),
    Start,
    Serve,
    Web,
    Tui(String),
    Request(Value, bool),
    Autostart(&'static str),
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

fn parse(args: &[String]) -> Result<Action, &'static str> {
    let mut words = Vec::new();
    let mut opts = serde_json::Map::new();
    let mut follow = false;
    let mut check = false;
    let mut iter = args.iter().map(String::as_str);
    while let Some(arg) = iter.next() {
        match arg {
            "--" => {
                words.extend(iter);
                break;
            }
            "--help" | "-h" => return Ok(Action::Help),
            "--follow" | "-f" if !follow => follow = true,
            "--check" if !check => check = true,
            "--limit" | "--provider" | "--project" | "--request-id" | "--session-id" | "--room"
            | "--name" | "--target" | "--expires" | "--ends" | "--confirm" | "--reply-to"
            | "--channel" | "--category" => {
                let key = arg[2..].replace('-', "_");
                let value = iter
                    .next()
                    .filter(|s| !s.is_empty())
                    .ok_or("missing option value")?;
                let value = if arg == "--limit" {
                    let n = value
                        .parse::<u32>()
                        .ok()
                        .filter(|n| (1..=100).contains(n))
                        .ok_or("expected limit 1 to 100")?;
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
                    return Err("duplicate option");
                }
            }
            x if x.starts_with('-') => return Err("unknown option; use -- before literal text"),
            x => words.push(x),
        }
    }
    if follow && words.first() != Some(&"tail") {
        return Err("--follow is only available with tail");
    }
    if check && words.as_slice() != ["update"] {
        return Err("--check is only available with update");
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
                _ => Err("expected autostart on, off or status"),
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
        [op @ ("approve" | "decline" | "remove"), member] => json!({"op":op,"member":member}),
        ["rename", name] => json!({"op":"room_rename","name":name}),
        ["extend"] => json!({"op":"room_extend"}),
        ["end"] => json!({"op":"room_end"}),
        ["leave"] => json!({"op":"room_leave"}),
        ["bind"] => json!({"op":"ask_binding"}),
        ["settings"] => json!({"op":"ask_settings"}),
        ["inbox"] => json!({"op":"ask_inbox"}),
        ["read"] => json!({"op":"read"}),
        ["notify"] => json!({"op":"notify_settings"}),
        ["notify", v @ ("on" | "off")] => json!({"op":"notify_settings","enabled":*v=="on"}),
        ["notify", "preview", v @ ("on" | "off")] => {
            json!({"op":"notify_settings","preview":*v=="on"})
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
        _ => return Err("invalid command; see pigeon --help"),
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
        "invite" => (&[], &["room", "name", "expires", "ends"]),
        "room_rename" => (&["room"], &[]),
        "room_extend" => (&["room", "ends"], &[]),
        "room_end" | "room_leave" => (&["room", "confirm"], &[]),
        "members" | "approve" | "decline" | "remove" | "ask_trust" | "ask_settings" | "read"
        | "ask_clear" => (&["room"], &[]),
        "ask_inbox" | "ask_log" | "ask_pause" => (&[], &["room"]),
        "notify_settings" if req.get("muted").is_some() => (&["room"], &[]),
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
        return Err("missing required option; see pigeon --help");
    }
    if opts
        .keys()
        .any(|k| !required.contains(&k.as_str()) && !allowed.contains(&k.as_str()))
    {
        return Err("option not valid for this command");
    }
    if op == "search"
        && opts
            .get("limit")
            .and_then(Value::as_u64)
            .is_some_and(|n| n > 50)
    {
        return Err("expected limit 1 to 50 for search");
    }
    if opts.contains_key("target") && !opts.contains_key("room") {
        return Err("--target requires --room");
    }
    if opts.contains_key("ends") && opts.contains_key("room") && op == "invite" {
        return Err("--ends applies to a new room; use extend for an existing one");
    }
    if let Some(ends) = opts.get("ends")
        && !matches!(ends.as_str(), Some("24h" | "48h" | "7d" | "none"))
    {
        return Err("expected --ends 24h, 48h, 7d or none");
    }
    // Ending or leaving deletes this device's copy, so repeat the room ID.
    if let Some(confirm) = opts.remove("confirm")
        && opts.get("room") != Some(&confirm)
    {
        return Err("--confirm must repeat the room ID; nothing changed");
    }
    if opts.contains_key("reply_to") && !opts.contains_key("room") {
        return Err("--reply-to requires --room");
    }
    if opts.contains_key("channel") && !opts.contains_key("room") {
        return Err("--channel requires --room");
    }
    if let Some(path) = opts.get_mut("project") {
        let canonical = std::fs::canonicalize(path.as_str().ok_or("invalid project")?)
            .map_err(|_| "cannot open project")?;
        if !canonical.is_dir() {
            return Err("project must be a directory");
        }
        *path = json!(canonical.to_str().ok_or("invalid project encoding")?);
    }
    req.as_object_mut().unwrap().extend(opts);
    if matches!(op.as_str(), "send" | "tail") && req["room"].is_null() {
        req["room"] = json!("local");
    }
    Ok(Action::Request(req, follow))
}

pub fn ensure() -> Result<(), String> {
    ipc::ensure(&env::current_exe().map_err(|_| "cannot locate pigeon")?)
}

fn run(action: Action, machine: bool) -> Result<(), String> {
    let print = |v: &Value| print_data(v, machine).map_err(|_| "output closed".to_string());
    match action {
        Action::Help => {
            if machine {
                print(&json!({"help":HELP}))
            } else {
                println!("{HELP}");
                Ok(())
            }
        }
        Action::Tui(room) => super::terminal::run(room),
        Action::Update(check) => update(check, machine),
        Action::Web => {
            ensure()?;
            pigeon_daemon::web::serve()
        }
        Action::Serve => ipc::serve(),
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
        Action::Start => {
            ensure()?;
            let status = ipc::request(&json!({"op":"status"}))?;
            hint(&status, machine);
            print(&status)
        }
        Action::Request(req, follow) => {
            if req["op"] != "stop" && req["op"] != "status" {
                ensure()?;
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
                if !machine && req["op"] == "search" && data.as_array().is_some_and(Vec::is_empty) {
                    println!("No matches.");
                    return Ok(());
                }
                print(&data)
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
            Err((2, "this command is interactive".to_string()))
        }
        Ok(action) => run(action, machine).map_err(|reason| (1, reason)),
        Err(reason) => Err((2, reason.into())),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, reason)) => {
            if machine {
                eprintln!("{}", json!({"ok":false,"error":reason}));
            } else {
                eprintln!("pigeon: {}", clean(&reason));
            }
            ExitCode::from(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn req(a: &[&str]) -> Result<Action, &'static str> {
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
