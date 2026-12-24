//! `pigeon watch`: see and name the coding agents running on this machine.
//! `pigeon watch hook` is called by agent hooks: it prints nothing, always
//! exits 0, never starts the daemon and gives up after two seconds.
//! `pigeon watch hook claude --control` (opt-in) also prints what the owner
//! asked for in Pigeon (stop, a message, a pause that holds the tool, or an
//! answer to a permission prompt) in
//! the JSON Claude Code reads from hooks. It still fails open: if Pigeon is
//! not running or does not answer, the agent carries on.
use pigeon_daemon::ipc;
use pigeon_watch::{COLORS, Report, SPRITES, hook, terminal::Terminal};
use serde_json::{Value, json};
use std::{
    env,
    io::{self, Read},
    process::ExitCode,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// How long a control-mode hook holds a paused tool before it tells the
/// agent to stop and wait. Below the hook timeout printed by setup.
const HOLD: Duration = Duration::from_secs(840);
const HOLD_TIMEOUT_SECS: u64 = 900;
const PAUSED: &str =
    "The user paused you from Pigeon. Stop here, don't run more tools, and wait for them.";

pub const HELP: &str = r#"pigeon watch [COMMAND]

  watch                              Your agents: who needs you, who is working
  watch name KEY NAME [--sprite S] [--color C] [--task TEXT]
  watch name --folder PATH NAME ...  Name every agent that starts in PATH
  watch pin|unpin KEY                Keep an agent at the top of the list
  watch tag KEY [TAG...]             Set an agent's tags (none clears them)
  watch pin|tag --folder PATH ...    The same for every agent in PATH
  watch forget KEY|finished          Drop one agent, or every finished one
  watch setup claude|codex|generic   Print the hook setup to paste
  watch setup claude --control       Hooks that also take your answers and messages
  watch pause|resume|stop KEY        Control an agent whose hooks use --control
  watch allow|deny KEY ID            Answer its permission prompt
  watch say KEY TEXT                 Message it; delivered at its next step
  watch go KEY                       Show the terminal it runs in
  watch peek KEY                     Its latest reply, read from its transcript
  watch changes KEY                  Files changed in its folder, with line counts
  watch diff KEY FILE                The patch of one of those files
  watch hook claude|codex|generic    Called by agent hooks (reads stdin)

KEY is shown by `pigeon --json watch` (for example claude:SESSION).
Sprites: pigeon owl crow parrot robot ghost slime cat
Colors: coral amber lime teal sky violet rose slate
Hooks report the event, tool name, file name and terminal pane only. Prompts,
commands, tool input and answers stay with the agent; with --control, a
permission request is shown until it is answered. See docs/watch.md."#;

const MAX_HOOK_INPUT: u64 = 1024 * 1024;

fn quiet_send(report: Option<Report>) {
    let Some(mut report) = report else { return };
    if report.branch.is_none() {
        report.branch = report.folder.as_deref().and_then(hook::branch);
    }
    report.terminal = Terminal::from_env(|k| env::var(k).ok());
    let _ = ipc::request(&report.to_request());
}

/// The JSON a Claude Code hook prints for a directive, if any.
pub(crate) fn hook_output(directive: &Value, hook: &str) -> Option<Value> {
    let text = directive["text"].as_str().unwrap_or("");
    if hook == "PermissionRequest" {
        let decision = match directive["directive"].as_str()? {
            "allow" => json!({"behavior":"allow"}),
            "deny" => json!({"behavior":"deny","message":"The user denied this from Pigeon."}),
            "stop" => json!({"behavior":"deny","message":"Stopped from Pigeon.","interrupt":true}),
            _ => return None,
        };
        return Some(json!({"hookSpecificOutput":{"hookEventName":hook,"decision":decision}}));
    }
    match directive["directive"].as_str()? {
        "stop" => Some(json!({"continue":false,"stopReason":"Stopped from Pigeon."})),
        "context" if matches!(hook, "PostToolUse" | "UserPromptSubmit") => Some(json!({
            "hookSpecificOutput":{"hookEventName":hook,"additionalContext":text}
        })),
        "continue" if hook == "Stop" => Some(json!({"decision":"block","reason":text})),
        "paused" if hook == "PreToolUse" => Some(json!({
            "hookSpecificOutput":{"hookEventName":"PreToolUse",
                "permissionDecision":"deny","permissionDecisionReason":PAUSED}
        })),
        _ => None,
    }
}

/// Ask Pigeon every second until it says something other than `hold`. `None`
/// when Pigeon can't be reached, `paused` when `HOLD` runs out.
fn wait(poll: &Value) -> Option<String> {
    let until = Instant::now() + HOLD;
    while Instant::now() < until {
        thread::sleep(Duration::from_secs(1));
        let reply = ipc::request(poll).ok()?;
        match reply["state"].as_str()? {
            "hold" => {}
            state => return Some(state.to_owned()),
        }
    }
    Some("paused".into())
}

/// Control mode: report, then print what the owner asked for. A pause holds
/// the tool until resumed or stopped; an open permission prompt waits for
/// Allow or Deny while the terminal can still answer it. Any failure to reach
/// Pigeon lets the agent carry on.
fn control_send(report: Option<Report>) {
    let Some(mut report) = report else { return };
    if report.branch.is_none() {
        report.branch = report.folder.as_deref().and_then(hook::branch);
    }
    let hook = report.hook.clone().unwrap_or_default();
    let Ok(mut directive) = ipc::request(&report.to_request()) else {
        return;
    };
    let mut poll = json!({"op":"watch_poll","provider":report.provider,"session":report.session});
    if directive["directive"] == "ask" {
        poll["ask"] = directive["id"].clone();
        poll["fingerprint"] = json!(report.fingerprint);
    }
    if directive["directive"] == "hold" || directive["directive"] == "ask" {
        let Some(state) = wait(&poll) else { return };
        directive = json!({"directive":state});
    }
    if let Some(out) = hook_output(&directive, &hook) {
        println!("{out}");
    }
}

/// Run from an agent hook. Never fails, never writes to stdout or stderr:
/// some agents read hook output as instructions.
fn hook_main(args: &[String]) {
    let control = args.iter().any(|a| a == "--control");
    let args: Vec<String> = args.iter().filter(|a| *a != "--control").cloned().collect();
    let args = args.as_slice();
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
    if control && provider == "claude" {
        control_send(hook::claude("claude", &v).map(|mut r| {
            r.control = true;
            r.hook = v["hook_event_name"]
                .as_str()
                .filter(|h| pigeon_watch::CONTROL_HOOKS.contains(h))
                .map(str::to_owned);
            r.transcript = v["transcript_path"]
                .as_str()
                .filter(|t| !t.is_empty())
                .map(str::to_owned);
            if r.hook.as_deref() == Some("PermissionRequest")
                && let Some((text, cut)) = hook::ask(&v)
            {
                r.ask = Some(text);
                r.ask_cut = cut;
            }
            r.terminal = Terminal::from_env(|k| env::var(k).ok());
            r
        }));
        return;
    }
    quiet_send(match provider {
        "claude" => hook::claude("claude", &v),
        // Agents whose hooks copy Claude Code's schema.
        "codex" | "opencode" | "agy" | "gemini" | "qwen" | "cursor" => hook::claude(provider, &v),
        "generic" => hook::generic(&v),
        _ => None,
    });
}

fn setup(which: &str, control: bool) -> Result<String, String> {
    if control && which != "claude" {
        return Err("--control works with Claude Code only: setup claude --control".into());
    }
    let exe = env::current_exe().map_err(|_| "cannot locate pigeon")?;
    let exe = exe.to_str().ok_or("pigeon path is not UTF-8")?;
    let flag = if control { " --control" } else { "" };
    let command = |p: &str| {
        if exe.contains([' ', '"', '\'', '\\']) {
            format!("\"{}\" watch hook {p}{flag}", exe.replace('"', "\\\""))
        } else {
            format!("{exe} watch hook {p}{flag}")
        }
    };
    match which {
        "claude" => {
            let cmd = command("claude");
            let entry = |matcher: bool, waits: bool| {
                let mut e = json!({"hooks":[{"type":"command","command":cmd,"timeout":5}]});
                // A paused tool or an open permission prompt waits, so give
                // it time.
                if control && waits {
                    e["hooks"][0]["timeout"] = json!(HOLD_TIMEOUT_SECS);
                }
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
                "Stop",
                "SubagentStart",
                "SubagentStop",
                "SessionEnd",
            ] {
                hooks.insert(event.into(), entry(false, false));
            }
            hooks.insert("PermissionRequest".into(), entry(false, true));
            for event in ["PreToolUse", "PostToolUse", "PostToolUseFailure"] {
                hooks.insert(event.into(), entry(true, true));
            }
            let block = serde_json::to_string_pretty(&json!({"hooks": hooks}))
                .map_err(|_| "cannot prepare setup")?;
            let note = if control {
                "With --control the hook also passes on what you ask in Pigeon: a pause holds\n\
                 the next tool (up to 14 minutes), stop ends the turn, your messages reach the\n\
                 agent at its next step, and you can allow or deny its permission prompts. It prints nothing otherwise, and if Pigeon is not\n\
                 running the agent carries on as usual."
            } else {
                "The hook prints nothing, so it never changes what Claude Code does.\n\
                 For pause, stop and messages from Pigeon, use: pigeon watch setup claude --control"
            };
            Ok(format!(
                "Easiest: install the Claude Code plugin, then start a new session.\n\n  \
                 claude plugin install pigeon --marketplace moneytosms/pigeon\n\n\
                 It runs these hooks with --control. Or set them up by hand, not both:\n\
                 merge this into the \"hooks\" of ~/.claude/settings.json (all projects)\n\
                 or .claude/settings.local.json (one project). Pigeon does not edit it for you.\n\
                 {note}\n\n{block}\n"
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
        Some(verb @ ("pause" | "resume" | "stop")) => match args.get(1..) {
            Some([key]) => Ok(json!({"op":"watch_control","key":key,"action":verb})),
            _ => Err(format!("watch {verb} KEY")),
        },
        Some(verb @ ("allow" | "deny")) => match args.get(1..) {
            Some([key, id]) => Ok(json!({"op":"watch_control","key":key,"action":verb,
                "id":id.parse::<u64>().map_err(|_| format!("watch {verb} KEY ID"))?})),
            _ => Err(format!("watch {verb} KEY ID")),
        },
        Some("go") => match args.get(1..) {
            Some([key]) => Ok(json!({"op":"watch_focus","key":key})),
            _ => Err("watch go KEY".into()),
        },
        Some("say") => match args.get(1..) {
            Some([key, words @ ..]) if !words.is_empty() => Ok(
                json!({"op":"watch_control","key":key,"action":"message","text":words.join(" ")}),
            ),
            _ => Err("watch say KEY TEXT".into()),
        },
        Some("changes") => match args.get(1..) {
            Some([key]) => Ok(json!({"op":"watch_changes","key":key})),
            _ => Err("watch changes KEY".into()),
        },
        Some("diff") => match args.get(1..) {
            Some([key, file]) => Ok(json!({"op":"watch_diff","key":key,"file":file})),
            _ => Err("watch diff KEY FILE".into()),
        },
        Some("peek") => match args.get(1..) {
            Some([key]) => Ok(json!({"op":"watch_peek","key":key})),
            _ => Err("watch peek KEY".into()),
        },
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
        for ask in a["asks"].as_array().into_iter().flatten() {
            for line in ask["text"].as_str().unwrap_or("").lines() {
                out.push_str(&format!("{indent}  | {}\n", clean(line)));
            }
            let (key, id) = (s("key"), &ask["id"]);
            out.push_str(&if ask["cut"] == true {
                format!("{indent}  Too long to allow here: read it in its terminal, or pigeon watch deny {key} {id}\n")
            } else {
                format!("{indent}  pigeon watch allow {key} {id}   (or deny)\n")
            });
        }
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

/// `watch changes` and `watch diff` for a terminal.
fn render_review(v: &Value) -> String {
    let clean = super::commands::clean;
    if v["state"] != "known" {
        return format!(
            "Can't read changes here: {}.\n",
            clean(v["reason"].as_str().unwrap_or("unknown"))
        );
    }
    if let Some(patch) = v["patch"].as_str() {
        let mut out: String = patch.lines().map(|l| format!("{}\n", clean(l))).collect();
        if v["cut"] == true {
            out.push_str("(patch cut at 256 KB)\n");
        }
        return out;
    }
    let files = v["files"].as_array().cloned().unwrap_or_default();
    let mut out = String::new();
    if files.is_empty() {
        out.push_str("No changes.\n");
    }
    for f in &files {
        let count = |k: &str| f[k].as_u64().map_or("-".to_owned(), |n| n.to_string());
        let what = if f["untracked"] == true {
            "new".to_owned()
        } else {
            format!("+{} -{}", count("added"), count("removed"))
        };
        out.push_str(&format!(
            "  {what:<12} {}\n",
            clean(f["path"].as_str().unwrap_or(""))
        ));
    }
    let hidden = v["withheld"].as_u64().unwrap_or(0) + v["not_listed"].as_u64().unwrap_or(0);
    if hidden > 0 {
        out.push_str(&format!(
            "  and {hidden} more not shown (hidden or sensitive names, or over 200)\n"
        ));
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
            let control = args.iter().any(|a| a == "--control");
            let which = args[1..]
                .iter()
                .find(|a| *a != "--control")
                .map(String::as_str)
                .unwrap_or("");
            let text = setup(which, control).map_err(|e| (2, e))?;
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
        } else if req["op"] == "watch_changes" || req["op"] == "watch_diff" {
            print!("{}", render_review(&data));
        } else if req["op"] == "watch_focus" {
            println!(
                "Shown in {}.",
                super::commands::clean(data["shown"].as_str().unwrap_or("its terminal"))
            );
        } else if req["op"] == "watch_peek" {
            match data["text"].as_str() {
                Some(t) => {
                    for line in t.lines() {
                        println!("{}", super::commands::clean(line));
                    }
                }
                None => println!("No reply yet."),
            }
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
        let claude = setup("claude", false).unwrap();
        assert!(claude.contains("PreToolUse") && claude.contains("watch hook claude"));
        assert!(!claude.contains("--control") || claude.contains("setup claude --control"));
        assert!(!claude.contains("watch hook claude --control"));
        assert!(setup("codex", false).unwrap().contains("notify = ["));
        assert!(setup("other", false).is_err());
        let control = setup("claude", true).unwrap();
        assert!(control.contains("watch hook claude --control"));
        assert!(control.contains(&format!("\"timeout\": {HOLD_TIMEOUT_SECS}")));
        assert!(setup("codex", true).is_err());
    }
    #[test]
    fn the_plugin_ships_the_same_hooks_as_setup() {
        let plugin: Value = serde_json::from_str(include_str!(
            "../../../integrations/claude-code/hooks/hooks.json"
        ))
        .unwrap();
        let text = setup("claude", true).unwrap();
        let mut printed: Value = serde_json::from_str(&text[text.find('{').unwrap()..]).unwrap();
        let ours = plugin["hooks"]["Stop"][0]["hooks"][0]["command"].clone();
        assert!(
            ours.as_str()
                .unwrap()
                .contains("watch hook claude --control")
        );
        for entry in printed["hooks"].as_object_mut().unwrap().values_mut() {
            entry[0]["hooks"][0]["command"] = ours.clone();
        }
        assert_eq!(plugin, printed);
    }
    #[test]
    fn control_commands_and_hook_output() {
        assert_eq!(
            parse(&args(&["pause", "claude:s1"])).unwrap(),
            json!({"op":"watch_control","key":"claude:s1","action":"pause"})
        );
        assert_eq!(
            parse(&args(&["say", "claude:s1", "use", "staging"])).unwrap()["text"],
            "use staging"
        );
        assert_eq!(
            parse(&args(&["peek", "claude:s1"])).unwrap(),
            json!({"op":"watch_peek","key":"claude:s1"})
        );
        assert!(parse(&args(&["say", "claude:s1"])).is_err());
        assert_eq!(
            parse(&args(&["diff", "claude:s1", "src/a.rs"])).unwrap(),
            json!({"op":"watch_diff","key":"claude:s1","file":"src/a.rs"})
        );
        assert!(parse(&args(&["diff", "claude:s1"])).is_err());
        let listed = render_review(
            &json!({"state":"known","withheld":1,"not_listed":0,"files":[
            {"path":"a.rs","added":2,"removed":1,"untracked":false},
            {"path":"b\u{1b}[31m.rs","added":null,"removed":null,"untracked":true}]}),
        );
        assert!(listed.contains("+2 -1") && listed.contains("new") && listed.contains("1 more"));
        assert!(!listed.contains('\u{1b}'));
        assert!(
            render_review(&json!({"state":"unknown","reason":"not a Git repository"}))
                .contains("not a Git repository")
        );
        assert!(parse(&args(&["stop"])).is_err());
        let stop = hook_output(&json!({"directive":"stop"}), "PreToolUse").unwrap();
        assert_eq!(stop["continue"], false);
        let ctx = hook_output(&json!({"directive":"context","text":"hi"}), "PostToolUse").unwrap();
        assert_eq!(ctx["hookSpecificOutput"]["additionalContext"], "hi");
        assert_eq!(ctx["hookSpecificOutput"]["hookEventName"], "PostToolUse");
        let more = hook_output(&json!({"directive":"continue","text":"hi"}), "Stop").unwrap();
        assert_eq!(more, json!({"decision":"block","reason":"hi"}));
        let held = hook_output(&json!({"directive":"paused"}), "PreToolUse").unwrap();
        assert_eq!(held["hookSpecificOutput"]["permissionDecision"], "deny");
        let decision = |d: &str| {
            hook_output(&json!({"directive":d}), "PermissionRequest")
                .map(|v| v["hookSpecificOutput"]["decision"].clone())
        };
        assert_eq!(decision("allow").unwrap(), json!({"behavior":"allow"}));
        assert_eq!(decision("deny").unwrap()["behavior"], "deny");
        assert_eq!(decision("stop").unwrap()["interrupt"], true);
        // The prompt ended elsewhere, or Pigeon ran out of time: say nothing.
        assert!(decision("go").is_none() && decision("paused").is_none());
        assert_eq!(
            parse(&args(&["allow", "claude:s1", "3"])).unwrap(),
            json!({"op":"watch_control","key":"claude:s1","action":"allow","id":3})
        );
        assert!(parse(&args(&["allow", "claude:s1"])).is_err());
        // Nothing to say, or a directive on a hook that can't carry it.
        assert!(hook_output(&json!({"directive":"none"}), "Stop").is_none());
        assert!(hook_output(&json!({"ok":true}), "Stop").is_none());
        assert!(hook_output(&json!({"directive":"context","text":"x"}), "Stop").is_none());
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
