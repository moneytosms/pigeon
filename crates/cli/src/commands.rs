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
  rooms | members --room ID
  invite [--room ID] [--name NAME]   Create a room or another one-use link
  join LINK                          Request access; wait for host approval
  approve | decline | remove --room ID MEMBER_ID
  send --room ID --target MEMBER_ID QUESTION
  channels --room ID                 List channels in display order
  channel create --room ID [--category LABEL] NAME   Host only
  channel rename --room ID CH NAME | archive|unarchive --room ID CH
  channel move --room ID CH POSITION | category --room ID CH [LABEL]
  channel topic --room ID CH [TOPIC] Host only; no TOPIC clears it
  channel context --room ID CH FIELD [TEXT]   purpose|repository|workstream|
                                     conventions|owners; no TEXT clears it
  pin | unpin --room ID [--channel CH] MESSAGE_ID   Host only
  pins --room ID [--channel CH]      Pinned messages, oldest pin first
  bind --room ID --provider ID --project PATH
  settings --room ID                 Show binding, trust and pause state
  inbox | log [--room ID]            Private requests or sent log
  review REQUEST_ID prepare|decline | review REQUEST_ID approve [EDITED_TEXT]
  trust --room ID MEMBER_ID on|off
  pause on|off                       Pause or resume trusted auto-replies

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
    } else {
        writeln!(out, "{}", clean(&item.to_string()))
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
    let mut line = format!(
        "{}. #{}{}{}  {}",
        c["position"],
        clean(c["name"].as_str().unwrap_or("?")),
        category,
        archived,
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
    Start,
    Serve,
    Web,
    Tui(String),
    Request(Value, bool),
}

fn parse(args: &[String]) -> Result<Action, &'static str> {
    let mut words = Vec::new();
    let mut opts = serde_json::Map::new();
    let mut follow = false;
    let mut iter = args.iter().map(String::as_str);
    while let Some(arg) = iter.next() {
        match arg {
            "--" => {
                words.extend(iter);
                break;
            }
            "--help" | "-h" => return Ok(Action::Help),
            "--follow" | "-f" if !follow => follow = true,
            "--limit" | "--provider" | "--project" | "--request-id" | "--session-id" | "--room"
            | "--name" | "--target" | "--channel" | "--category" => {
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
        [op @ ("ask" | "query"), question] => json!({"op":op,"question":question}),
        ["cancel", id] => json!({"op":"cancel","request_id":id}),
        ["join", link] => json!({"op":"join","link":link}),
        [op @ ("approve" | "decline" | "remove"), member] => json!({"op":op,"member":member}),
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
        _ => return Err("invalid command; see pigeon --help"),
    };
    let op = req["op"].as_str().unwrap().to_string();
    let (required, allowed): (&[&str], &[&str]) = match op.as_str() {
        "send" => (&[], &["room", "target", "channel"]),
        "tail" => (&[], &["room", "limit", "channel"]),
        "channels" | "channel_rename" | "channel_archive" | "channel_move" | "channel_topic" => {
            (&["room"], &[])
        }
        "pin" | "unpin" | "pins" => (&["room"], &["channel"]),
        "channel_create" => (&["room"], &["category"]),
        "invite" => (&[], &["room", "name"]),
        "members" | "approve" | "decline" | "remove" | "ask_trust" | "ask_settings" => {
            (&["room"], &[])
        }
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
        return Err("missing required option; see pigeon --help");
    }
    if opts
        .keys()
        .any(|k| !required.contains(&k.as_str()) && !allowed.contains(&k.as_str()))
    {
        return Err("option not valid for this command");
    }
    if opts.contains_key("target") && !opts.contains_key("room") {
        return Err("--target requires --room");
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
        Action::Web => {
            ensure()?;
            pigeon_daemon::web::serve()
        }
        Action::Serve => ipc::serve(),
        Action::Start => {
            ensure()?;
            print(&ipc::request(&json!({"op":"status"}))?)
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
                print(&ipc::request(&req)?)
            }
        }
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
    fn render_inert() {
        assert_eq!(clean("Hi\x1b[1m\u{202e}\n👋"), "Hi�[1m�↵👋");
    }
}
