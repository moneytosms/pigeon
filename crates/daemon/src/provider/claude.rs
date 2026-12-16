//! Claude Code: owner-reviewed, tool-free print mode. No prompts in argv.
//! Managed settings can still apply, so this is never an automatic provider.
use super::{Provider, Readiness, Session, guard};
use serde_json::{Value, json};
use std::{path::Path, sync::atomic::AtomicBool};

pub struct Adapter;
const ERR: &str = "claude_unavailable";
const ARGS: &[&str] = &[
    "--safe-mode",
    "--restricted",
    "--strict-mcp-config",
    "--mcp-config",
    r#"{"mcpServers":{}}"#,
    "--tools",
    "",
    "--disallowedTools",
    "*",
    "--no-session-persistence",
    "--settings",
    r#"{"disableAllHooks":true}"#,
    "--permission-mode",
    "dontAsk",
    "--max-turns",
    "1",
    "--output-format",
    "json",
    "--print",
];
fn login(out: &guard::Output) -> Option<bool> {
    let s: Value = serde_json::from_str(&out.stdout).ok()?;
    match (out.code, s["loggedIn"].as_bool(), s["authMethod"].as_str()) {
        (Some(0), Some(true), Some("claude.ai")) => Some(true),
        (Some(1), Some(false), Some("none")) => Some(false),
        _ => None,
    }
}
fn rows(project: &Path, output: &str) -> Result<Vec<Session>, String> {
    let items: Value = serde_json::from_str(output).map_err(|_| ERR)?;
    let mut rows = vec![];
    for t in items.as_array().ok_or(ERR)?.iter().take(64) {
        if t["cwd"] != json!(project)
            || !matches!(t["kind"].as_str(), Some("background" | "interactive"))
        {
            continue;
        }
        let Some(at) = t["startedAt"].as_u64() else {
            continue;
        };
        let Some(id) = t["sessionId"]
            .as_str()
            .or_else(|| t["id"].as_str())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let state = if t["pid"].as_u64().is_some_and(|p| p > 0)
            && matches!(t["status"].as_str(), Some("busy" | "waiting" | "idle"))
        {
            "running"
        } else {
            "recent"
        };
        rows.push(Session {
            id: guard::handle("claude", project, id),
            project: project.to_string_lossy().into_owned(),
            state: state.into(),
            at: at / 1000,
        });
    }
    rows.sort_by_key(|s| std::cmp::Reverse(s.at));
    Ok(rows)
}
fn sessions(project: &Path, cancel: &AtomicBool) -> Result<Vec<Session>, String> {
    let w = guard::workspace()?;
    let bin = guard::executable("claude").ok_or(ERR)?;
    let out = guard::run(
        &bin,
        &[
            "agents",
            "--json",
            "--all",
            "--cwd",
            project.to_str().ok_or(ERR)?,
        ],
        "",
        w.path(),
        10,
        cancel,
    )?;
    if !out.success {
        return Err(ERR.into());
    }
    rows(project, &out.stdout)
}
fn result(out: &guard::Output) -> Result<String, String> {
    let data: Value = serde_json::from_str(&out.stdout).map_err(|_| ERR)?;
    if !out.success
        || data["is_error"] != false
        || data["type"] != "result"
        || data["subtype"] != "success"
        || !data["permission_denials"]
            .as_array()
            .is_some_and(Vec::is_empty)
        || data["subagent_stats"]["spawned"].as_u64().unwrap_or(0) > 0
        || data["usage"]["server_tool_use"]
            .as_object()
            .is_some_and(|c| c.values().any(|v| v.as_u64() != Some(0)))
    {
        return Err(ERR.into());
    }
    guard::answer(&data["result"])
}
impl Provider for Adapter {
    fn detect(&self) -> Readiness {
        let mut r = Readiness {
            id: "claude".into(),
            installed: false,
            version: None,
            signed_in: None,
            sign_in: "claude auth login".into(),
            approval_only: true,
        };
        let Some(bin) = guard::executable("claude") else {
            return r;
        };
        r.installed = true;
        let Ok(w) = guard::workspace() else { return r };
        let status =
            |args: &[&str]| guard::run(&bin, args, "", w.path(), 6, &AtomicBool::new(false)).ok();
        r.version = status(&["--version"])
            .filter(|o| o.success)
            .and_then(|o| guard::version(o.stdout.trim().strip_suffix(" (Claude Code)")?));
        if r.version.is_some() {
            r.signed_in = status(&["auth", "status"]).as_ref().and_then(login);
        }
        r
    }
    fn sessions(&self, project: &Path) -> Result<Vec<Session>, String> {
        sessions(project, &AtomicBool::new(false))
    }
    fn ask_with_context(
        &self,
        project: &Path,
        question: &str,
        session_id: Option<&str>,
        cancelled: &AtomicBool,
        board: bool,
        context: &super::RoomContext,
    ) -> Result<String, String> {
        let bin = guard::executable("claude").ok_or(ERR)?;
        let work = guard::workspace()?;
        if login(&guard::run(
            &bin,
            &["auth", "status"],
            "",
            work.path(),
            6,
            cancelled,
        )?) != Some(true)
        {
            return Err("claude_login_required".into());
        }
        let prompt = if let Some(id) = session_id {
            guard::session_prompt(sessions(project, cancelled)?, id, question)?
        } else if board {
            guard::board_prompt(project, question)?
        } else {
            guard::room_prompt(project, question, context)?
        };
        result(&guard::run(
            &bin,
            ARGS,
            &prompt,
            work.path(),
            90,
            cancelled,
        )?)
    }
}
