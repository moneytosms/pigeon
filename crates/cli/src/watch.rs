//! `pigeon watch`: see and name the coding agents running on this machine.
//! `pigeon watch hook` is called by agent hooks: it prints nothing, always
//! exits 0, never starts the daemon and gives up after two seconds.
use pigeon_daemon::ipc;
use pigeon_watch::{COLORS, Report, SPRITES, hook};
use serde_json::{Value, json};
use std::{
    env,
    io::{self, Read},
    process::ExitCode,
    time::{SystemTime, UNIX_EPOCH},
};

pub const HELP: &str = r#"pigeon watch [COMMAND]

  watch                              Your agents: who needs you, who is working
  watch name KEY NAME [--sprite S] [--color C] [--task TEXT]
  watch name --folder PATH NAME ...  Name every agent that starts in PATH
  watch pin|unpin KEY                Keep an agent at the top of the list
  watch tag KEY [TAG...]             Set an agent's tags (none clears them)
  watch pin|tag --folder PATH ...    The same for every agent in PATH
  watch forget KEY|finished          Drop one agent, or every finished one
  watch setup claude|codex|generic   Print the hook setup to paste
  watch hook claude|codex|generic    Called by agent hooks (reads stdin)

KEY is shown by `pigeon --json watch` (for example claude:SESSION).
Sprites: pigeon owl crow parrot robot ghost slime cat
Colors: coral amber lime teal sky violet rose slate
Hooks report the event, tool name and file name only. Prompts, commands,
tool input and answers stay with the agent. See docs/watch.md."#;

const MAX_HOOK_INPUT: u64 = 1024 * 1024;

fn quiet_send(report: Option<Report>) {
    let Some(mut report) = report else { return };
    if report.branch.is_none() {
        report.branch = report.folder.as_deref().and_then(hook::branch);
    }
    let _ = ipc::request(&report.to_request());
}

/// Run from an agent hook. Never fails, never writes to stdout or stderr:
/// some agents read hook output as instructions.
fn hook_main(args: &[String]) {
    let provider = args.first().map(String::as_str).unwrap_or("");
    if provider == "codex" && args.len() >= 2 {
        // Codex `notify` passes its JSON as the last argument.
        if let Ok(v) = serde_json::from_str::<Value>(&args[args.len() - 1]) {
            quiet_send(hook::codex_notify(&v));
        }
        return;
    }
    let mut input = Vec::new();
    if io::stdin()
        .lock()
        .take(MAX_HOOK_INPUT)
        .read_to_end(&mut input)
        .is_err()
    {
        return;
    }
    let Ok(v) = serde_json::from_slice::<Value>(&input) else {
        return;
    };
    quiet_send(match provider {
        "claude" => hook::claude("claude", &v),
        // Agents whose hooks copy Claude Code's schema.
        "codex" | "opencode" | "agy" | "gemini" | "qwen" | "cursor" => hook::claude(provider, &v),
        "generic" => hook::generic(&v),
        _ => None,
    });
}

fn setup(which: &str) -> Result<String, String> {
    let exe = env::current_exe().map_err(|_| "cannot locate pigeon")?;
    let exe = exe.to_str().ok_or("pigeon path is not UTF-8")?;
    let command = |p: &str| {
        if exe.contains([' ', '"', '\'', '\\']) {
            format!("\"{}\" watch hook {p}", exe.replace('"', "\\\""))
        } else {
            format!("{exe} watch hook {p}")
        }
    };
    match which {
        "claude" => {
            let cmd = command("claude");
            let entry = |matcher: bool| {
                let mut e = json!({"hooks":[{"type":"command","command":cmd,"timeout":5}]});
                if matcher {
                    e["matcher"] = json!("*");
                }
                json!([e])
            };
            let mut hooks = serde_json::Map::new();
            for event in [
                "SessionStart",
                "UserPromptSubmit",
                "Notification",
                "PermissionRequest",
                "Stop",
                "SubagentStart",
                "SubagentStop",
                "SessionEnd",
            ] {
                hooks.insert(event.into(), entry(false));
            }
            for event in ["PreToolUse", "PostToolUse", "PostToolUseFailure"] {
                hooks.insert(event.into(), entry(true));
            }
            let block = serde_json::to_string_pretty(&json!({"hooks": hooks}))
                .map_err(|_| "cannot prepare setup")?;
            Ok(format!(
                "Merge this into the \"hooks\" of ~/.claude/settings.json (all projects)\n\
                 or .claude/settings.local.json (one project). Pigeon does not edit it for you.\n\
                 The hook prints nothing, so it never changes what Claude Code does.\n\n{block}\n"
            ))
        }
        "codex" => Ok(format!(
            "Add this line to ~/.codex/config.toml (or extend an existing notify list).\n\
             Codex then reports each finished turn, so the watch shows the session\n\
             as ready for you. Pigeon does not edit the file for you.\n\n\
             notify = [{}, \"watch\", \"hook\", \"codex\"]\n",
            serde_json::to_string(exe).map_err(|_| "cannot prepare setup")?
        )),
        "generic" => Ok(format!(
            "Any script, plugin or agent can report by piping one JSON object to:\n\n  \
             {}\n\n\
             {{\"session\":\"job-7\",\"event\":\"working\",\"provider\":\"opencode\",\n \
             \"tool\":\"Build\",\"cwd\":\"/path/to/project\",\"title\":\"Nightly triage\",\n \
             \"parent\":\"lead-session\"}}\n\n\
             event: start working tool waiting idle done failed end\n\
             Optional: tool, detail, why, cwd, title, parent, agent, sub.\n",
            command("generic")
        )),
        _ => Err("setup claude|codex|generic".into()),
    }
}

fn parse(args: &[String]) -> Result<Value, String> {
    match args.first().map(String::as_str) {
        None | Some("list") => Ok(json!({"op":"watch"})),
        Some("forget") => match args.get(1..) {
            Some([key]) => Ok(json!({"op":"watch_forget","key":key})),
            _ => Err("watch forget KEY|finished".into()),
        },
        Some(verb @ ("pin" | "unpin" | "tag")) => {
            let mut req = json!({"op":"watch_label","scope":"agent"});
            let mut words: Vec<&String> = Vec::new();
            for a in &args[1..] {
                if a == "--folder" {
                    req["scope"] = json!("folder");
                } else {
                    words.push(a);
                }
            }
            let (key, tags) = words.split_first().ok_or("watch pin|unpin|tag KEY")?;
            req["key"] = json!(key);
            if verb == "tag" {
                req["tags"] = json!(tags);
            } else if !tags.is_empty() {
                return Err(format!("watch {verb} KEY"));
            } else {
                req["pinned"] = json!(verb == "pin");
            }
            Ok(req)
        }
        Some("name") => {
            let mut req = json!({"op":"watch_label","scope":"agent"});
            let mut words = Vec::new();
            let mut it = args[1..].iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--folder" => req["scope"] = json!("folder"),
                    "--sprite" | "--color" | "--task" => {
                        let v = it.next().ok_or("missing value")?;
                        req[&a[2..]] = json!(v);
                    }
                    "--" => {
                        words.extend(it.by_ref().cloned());
                    }
                    _ => words.push(a.clone()),
                }
            }
            match words.as_slice() {
                [key] => req["key"] = json!(key),
                [key, name @ ..] => {
                    req["key"] = json!(key);
                    req["name"] = json!(name.join(" "));
                }
                _ => return Err("watch name KEY NAME".into()),
            }
            Ok(req)
        }
        _ => Err("unknown watch command; see pigeon watch --help".into()),
    }
}

fn ago(now: u64, at: u64) -> String {
    let s = now.saturating_sub(at);
    match s {
        0..60 => "now".into(),
        60..3600 => format!("{}m", s / 60),
        3600..86400 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86400),
    }
}

pub fn render(v: &Value) -> String {
    let clean = super::commands::clean;
    let now = v["now"].as_u64().unwrap_or_else(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    });
    let agents = v["agents"].as_array().cloned().unwrap_or_default();
    if agents.is_empty() {
        return "No agents reported yet. Run `pigeon watch setup claude` to connect Claude Code.\n"
            .into();
    }
    let mut out = String::new();
    let counts = &v["counts"];
    out.push_str(&format!(
        "{} need you · {} working · {} your turn · {} finished\n",
        v["needs_you"].as_u64().unwrap_or(0),
        counts["working"].as_u64().unwrap_or(0),
        counts["idle"].as_u64().unwrap_or(0),
        counts["done"].as_u64().unwrap_or(0) + counts["failed"].as_u64().unwrap_or(0),
    ));
    let mut section = "";
    for a in &agents {
        let heading = if a["needs_you"] == true {
            "Needs you"
        } else {
            match a["state"].as_str() {
                Some("working") => "Working",
                Some("idle") => "Your turn",
                _ => "Finished",
            }
        };
        if heading != section {
            section = heading;
            out.push_str(&format!("\n{heading}\n"));
        }
        let s = |k: &str| a[k].as_str().map(clean).unwrap_or_default();
        let indent = if a["parent"].is_string() {
            "    └ "
        } else {
            "  "
        };
        let what = if a["looping"] == true {
            format!("same {} call repeated", s("tool"))
        } else if a["quiet"] == true {
            "no report for 10 minutes".into()
        } else if !s("why").is_empty() {
            s("why")
        } else if a["state"] == "working" && !s("tool").is_empty() {
            let d = s("detail");
            if d.is_empty() {
                s("tool")
            } else {
                format!("{} {d}", s("tool"))
            }
        } else {
            match a["state"].as_str() {
                Some("idle") => "ready for your next message".into(),
                Some("done") => "finished".into(),
                _ => s("state"),
            }
        };
        let branch = s("branch");
        let cost = a["usage"]["cost"]
            .as_f64()
            .filter(|c| *c > 0.0)
            .map(|c| format!("  ${c:.2}"))
            .unwrap_or_default();
        out.push_str(&format!(
            "{indent}{:<24} {:<8} {:<34} {:>4}  {}{}{cost}\n",
            s("name"),
            s("provider"),
            what.chars().take(34).collect::<String>(),
            ago(now, a["last_at"].as_u64().unwrap_or(0)),
            s("place"),
            if branch.is_empty() {
                String::new()
            } else {
                format!(" ({branch})")
            },
        ));
        let tags: Vec<String> = a["tags"]
            .as_array()
            .map(|t| {
                t.iter()
                    .filter_map(Value::as_str)
                    .map(|t| format!("#{}", clean(t)))
                    .collect()
            })
            .unwrap_or_default();
        let pin = if a["pinned"] == true && !a["parent"].is_string() {
            "pinned"
        } else {
            ""
        };
        let extra = [pin.to_owned(), tags.join(" ")]
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        match (s("task").is_empty(), extra.is_empty()) {
            (false, false) => out.push_str(&format!("{indent}  {} · {extra}\n", s("task"))),
            (false, true) => out.push_str(&format!("{indent}  {}\n", s("task"))),
            (true, false) => out.push_str(&format!("{indent}  {extra}\n")),
            (true, true) => {}
        }
    }
    out
}

pub fn main(args: &[String], machine: bool) -> ExitCode {
    if args.first().is_some_and(|a| a == "hook") {
        hook_main(&args[1..]);
        return ExitCode::SUCCESS;
    }
    let result = (|| -> Result<(), (u8, String)> {
        if matches!(
            args.first().map(String::as_str),
            Some("--help" | "-h" | "help")
        ) {
            if machine {
                println!("{}", json!({"ok":true,"data":{"help":HELP}}));
            } else {
                println!("{HELP}");
            }
            return Ok(());
        }
        if args.first().is_some_and(|a| a == "setup") {
            let text = setup(args.get(1).map(String::as_str).unwrap_or("")).map_err(|e| (2, e))?;
            print!("{text}");
            return Ok(());
        }
        let req = parse(args).map_err(|e| (2, e))?;
        for (field, list) in [("sprite", &SPRITES[..]), ("color", &COLORS[..])] {
            if let Some(v) = req[field].as_str()
                && !v.is_empty()
                && !list.contains(&v)
            {
                return Err((2, format!("{field} must be one of: {}", list.join(" "))));
            }
        }
        super::commands::ensure().map_err(|e| (1, e))?;
        let data = ipc::request(&req).map_err(|e| (1, e))?;
        if machine {
            println!("{}", json!({"ok":true,"data":data}));
        } else {
            print!("{}", render(&data));
        }
        Ok(())
    })();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, reason)) => {
            if machine {
                eprintln!("{}", json!({"ok":false,"error":reason}));
            } else {
                let text = super::help::explain(&reason)
                    .map_or_else(|| super::commands::clean(&reason), str::to_string);
                eprintln!("pigeon: {text}");
            }
            ExitCode::from(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }
    #[test]
    fn parses_names_and_forget() {
        assert_eq!(parse(&args(&[])).unwrap(), json!({"op":"watch"}));
        assert_eq!(
            parse(&args(&[
                "name",
                "claude:s1",
                "Docs",
                "bot",
                "--sprite",
                "owl"
            ]))
            .unwrap(),
            json!({"op":"watch_label","scope":"agent","key":"claude:s1","name":"Docs bot","sprite":"owl"})
        );
        assert_eq!(
            parse(&args(&["name", "--folder", "/w/sva", "Sva crew"])).unwrap()["scope"],
            "folder"
        );
        assert_eq!(
            parse(&args(&["forget", "finished"])).unwrap(),
            json!({"op":"watch_forget","key":"finished"})
        );
        assert!(parse(&args(&["name"])).is_err());
        assert!(parse(&args(&["explode"])).is_err());
        assert!(parse(&args(&["name", "k", "--sprite"])).is_err());
        assert_eq!(
            parse(&args(&["pin", "claude:s1"])).unwrap(),
            json!({"op":"watch_label","scope":"agent","key":"claude:s1","pinned":true})
        );
        assert_eq!(
            parse(&args(&["unpin", "--folder", "/w/sva"])).unwrap(),
            json!({"op":"watch_label","scope":"folder","key":"/w/sva","pinned":false})
        );
        assert_eq!(
            parse(&args(&["tag", "claude:s1", "release", "docs"])).unwrap()["tags"],
            json!(["release", "docs"])
        );
        assert_eq!(
            parse(&args(&["tag", "claude:s1"])).unwrap()["tags"],
            json!([])
        );
        assert!(parse(&args(&["pin"])).is_err());
        assert!(parse(&args(&["pin", "k", "extra"])).is_err());
    }
    #[test]
    fn setup_snippets_name_only_this_binary() {
        let claude = setup("claude").unwrap();
        assert!(claude.contains("PreToolUse") && claude.contains("watch hook claude"));
        assert!(setup("codex").unwrap().contains("notify = ["));
        assert!(setup("other").is_err());
    }
    #[test]
    fn render_groups_and_cleans() {
        let v = json!({"now":1000,"needs_you":1,"counts":{"working":1},"agents":[
            {"key":"claude:a","name":"Ok\u{1b}[31m","provider":"claude","state":"waiting","needs_you":true,"why":"Permission to use Bash","last_at":990,"place":"w/sva","branch":"main"},
            {"key":"claude:b","name":"B","provider":"claude","state":"working","needs_you":false,"tool":"Edit","detail":"a.rs","last_at":900,"place":"w/sva","parent":"claude:a"}
        ]});
        let text = render(&v);
        assert!(text.contains("Needs you") && text.contains("Working"));
        assert!(text.contains("Edit a.rs") && text.contains("(main)"));
        assert!(!text.contains('\u{1b}'));
        assert!(render(&json!({"agents":[]})).contains("watch setup claude"));
    }
}
