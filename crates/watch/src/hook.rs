//! Turn a provider hook payload into a `Report`. The payload is untrusted
//! local data: only the event, ids, the tool name, a file name and a hash of
//! the tool call leave this module. Prompts, commands, tool inputs, tool
//! output and answers are dropped here.
use super::{Event, Report, clean, valid_id};
use serde_json::Value;
use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    io::Read,
    path::{Path, PathBuf},
};

fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn id_of(v: &Value, key: &str) -> Option<String> {
    str_of(v, key)
        .filter(|s| valid_id(s, 128))
        .map(str::to_owned)
}

fn base_name(path: &str) -> Option<String> {
    let name = path.rsplit(['/', '\\']).find(|p| !p.is_empty())?;
    clean(name, 60)
}

fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?;
    clean(host, 60)
}

/// A file name, subagent type or web host: enough to tell agents apart,
/// never the content of a command or an edit.
fn detail(tool: &str, input: &Value) -> Option<String> {
    for key in ["file_path", "notebook_path", "path"] {
        if let Some(p) = str_of(input, key) {
            return base_name(p);
        }
    }
    if matches!(tool, "Task" | "Agent") {
        return str_of(input, "subagent_type").and_then(|s| clean(s, 40));
    }
    if let Some(url) = str_of(input, "url") {
        return host_of(url);
    }
    None
}

fn fingerprint(tool: &str, input: &Value) -> String {
    let mut h = DefaultHasher::new();
    tool.hash(&mut h);
    input.to_string().hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Claude Code hook input (also used by agents that copy its schema).
pub fn claude(provider: &str, v: &Value) -> Option<Report> {
    let session = id_of(v, "session_id")?;
    let tool = str_of(v, "tool_name").and_then(|t| clean(t, 40));
    let input = v.get("tool_input").cloned().unwrap_or(Value::Null);
    let mut r = Report {
        provider: provider.into(),
        session,
        agent: id_of(v, "agent_id"),
        sub: str_of(v, "agent_type").and_then(|s| clean(s, 40)),
        folder: str_of(v, "cwd").map(str::to_owned),
        ..Default::default()
    };
    let name = str_of(v, "hook_event_name")?;
    r.event = Some(match name {
        "SessionStart" => Event::Start,
        "UserPromptSubmit" => Event::Prompt,
        "PreToolUse" => {
            let t = tool.clone()?;
            r.detail = detail(&t, &input);
            r.fingerprint = Some(fingerprint(&t, &input));
            r.tool = Some(t);
            Event::Tool
        }
        "PostToolUse" => {
            r.fingerprint = tool.map(|t| fingerprint(&t, &input));
            Event::ToolDone
        }
        "PostToolUseFailure" => {
            r.fingerprint = tool.as_ref().map(|t| fingerprint(t, &input));
            r.tool = tool;
            Event::ToolFailed
        }
        "PermissionRequest" => {
            r.fingerprint = tool.as_ref().map(|t| fingerprint(t, &input));
            r.tool = tool;
            Event::Waiting
        }
        "Notification" => match str_of(v, "notification_type") {
            Some("permission_prompt" | "elicitation_dialog") => {
                r.why = str_of(v, "message").and_then(|m| clean(m, 160));
                Event::Waiting
            }
            Some("idle_prompt") => Event::Idle,
            Some(_) => return None,
            // Older versions send only a message.
            None => {
                let m = str_of(v, "message")?;
                if m.to_ascii_lowercase().contains("permission") {
                    r.why = clean(m, 160);
                    Event::Waiting
                } else {
                    Event::Idle
                }
            }
        },
        "PreCompact" => {
            r.tool = Some("Compact".into());
            Event::Tool
        }
        "Stop" => Event::Idle,
        "SubagentStart" => Event::SubStart,
        "SubagentStop" => Event::SubStop,
        "SessionEnd" => Event::End,
        _ => return None,
    });
    // A subagent's start and stop are about the subagent, not the session.
    if !matches!(r.event, Some(Event::SubStart | Event::SubStop)) && r.agent.is_none() {
        r.sub = None;
    }
    Some(r)
}

/// What a permission prompt asks to run, for the owner to read and answer in
/// control mode: every input field, the command first. `None` for prompts
/// that need more than yes or no.
pub fn ask(v: &Value) -> Option<(String, bool)> {
    let tool = str_of(v, "tool_name")?;
    if matches!(tool, "AskUserQuestion" | "ExitPlanMode") {
        return None;
    }
    let input = v.get("tool_input")?.as_object()?;
    let mut lines: Vec<String> = Vec::new();
    if let Some(c) = input.get("command").and_then(Value::as_str) {
        lines.push(c.to_owned());
    }
    for (k, v) in input {
        match v {
            Value::String(_) if k == "command" => {}
            Value::String(s) => lines.push(format!("{k}: {s}")),
            v => lines.push(format!("{k}: {v}")),
        }
    }
    Some(super::visible(&lines.join("\n"), super::MAX_ASK))
}

/// Codex `notify` program payload (passed as the last argument).
pub fn codex_notify(v: &Value) -> Option<Report> {
    if str_of(v, "type") != Some("agent-turn-complete") {
        return None;
    }
    Some(Report {
        provider: "codex".into(),
        session: id_of(v, "thread-id").or_else(|| id_of(v, "thread_id"))?,
        event: Some(Event::Idle),
        folder: str_of(v, "cwd").map(str::to_owned),
        ..Default::default()
    })
}

/// The documented generic schema for scripts, plugins and other agents:
/// `{"session","event","provider"?,"tool"?,"detail"?,"why"?,"cwd"?,
///   "parent"?,"agent"?,"sub"?,"title"?}`. Events also accept `working`.
pub fn generic(v: &Value) -> Option<Report> {
    let event = match str_of(v, "event")? {
        "working" => Event::Prompt,
        e => Event::parse(e)?,
    };
    Some(Report {
        provider: id_of(v, "provider")
            .filter(|p| p.len() <= 24)
            .unwrap_or_else(|| "script".into()),
        session: id_of(v, "session")?,
        agent: id_of(v, "agent"),
        sub: str_of(v, "sub").and_then(|s| clean(s, 40)),
        event: Some(event),
        tool: str_of(v, "tool").and_then(|s| clean(s, 40)),
        detail: str_of(v, "detail").and_then(|s| clean(s, 80)),
        why: str_of(v, "why").and_then(|s| clean(s, 160)),
        folder: str_of(v, "cwd").map(str::to_owned),
        title: str_of(v, "title").and_then(|s| clean(s, 120)),
        parent: id_of(v, "parent"),
        ..Default::default()
    })
}

fn read_small(path: &Path) -> Option<String> {
    let mut s = String::new();
    fs::File::open(path)
        .ok()?
        .take(4096)
        .read_to_string(&mut s)
        .ok()?;
    Some(s)
}

/// The checked-out branch of `folder`, read from `.git/HEAD` without running
/// Git (no hooks, config or helpers). Handles linked worktrees.
pub fn branch(folder: &str) -> Option<String> {
    let mut dir = PathBuf::from(folder);
    if !dir.is_absolute() {
        return None;
    }
    for _ in 0..32 {
        let dot = dir.join(".git");
        let git_dir = if dot.is_dir() {
            Some(dot)
        } else if dot.is_file() {
            let text = read_small(&dot)?;
            let target = text.strip_prefix("gitdir:")?.trim();
            let p = PathBuf::from(target);
            Some(if p.is_absolute() { p } else { dir.join(p) })
        } else {
            None
        };
        if let Some(g) = git_dir {
            let head = read_small(&g.join("HEAD"))?;
            let head = head.trim();
            return match head.strip_prefix("ref: refs/heads/") {
                Some(b) => clean(b, 80),
                None => head.get(..7).map(|h| format!("detached {h}")),
            };
        }
        if !dir.pop() {
            return None;
        }
    }
    None
}
