//! OpenCode CLI: never start an HTTP server, attach to another user's session,
//! or give the model the real working directory. See adapter-limits.md.
use super::{Provider, Readiness, Session, guard};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

pub struct Adapter;
const NAME: &str = "opencode";
const UNAVAILABLE: &str = "OpenCode unavailable";
const REVIEW: &str = "OpenCode could not verify a tools-off agent; no question was sent";

pub(super) fn version(output: &str) -> Option<String> {
    let trimmed = output.trim();
    let n = trimmed
        .strip_prefix("agy version ")
        .or_else(|| trimmed.strip_prefix("agy "))
        .unwrap_or(trimmed)
        .trim_start_matches('v');
    let parts: Vec<_> = n.split('.').collect();
    (parts.len() == 3
        && parts
            .iter()
            .all(|s| !s.is_empty() && s.len() <= 5 && s.bytes().all(|b| b.is_ascii_digit())))
    .then(|| guard::version(n))
    .flatten()
}

// Credentials are observed by the vendor. Inventory is not proof of a valid
// model subscription or an unexpired token, and API keys are not OAuth.
fn oauth_listing(text: &str) -> Option<bool> {
    let mut count = None;
    let mut oauth = false;
    for line in text.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields.first() == Some(&"└")
            && fields.len() == 3
            && matches!(fields[2], "credential" | "credentials")
        {
            if count.is_some() {
                return None;
            }
            count = fields[1].parse::<u32>().ok();
        }
        if line.starts_with('●') || line.starts_with('◆') || line.starts_with('│') {
            // OpenCode colors the auth type even with NO_COLOR.
            oauth |= line
                .split("\x1b[")
                .flat_map(|part| part.split_whitespace())
                .any(|word| {
                    word == "oauth"
                        || word.split_once('m').is_some_and(|(prefix, word)| {
                            word == "oauth"
                                && prefix.bytes().all(|c| c.is_ascii_digit() || c == b';')
                        })
                });
        }
    }
    match (count, oauth) {
        (Some(0), false) => Some(false),
        (Some(1..), true) => Some(true),
        _ => None,
    }
}

fn version_probe(binary: &Path, cwd: &Path, cancel: &AtomicBool) -> Option<String> {
    let out = guard::run(binary, &["--version"], "", cwd, 5, cancel).ok()?;
    if !out.success {
        return None;
    }
    version(&out.stdout)
}

fn approved_toolset(agent: &Value) -> bool {
    if agent["name"] != "pigeon"
        || agent["mode"] != "primary"
        || agent["native"] != false
        || agent["description"] != "Pigeon source review, no tools"
        || agent.get("prompt").is_some()
        || !agent["options"].as_object().is_some_and(|o| o.is_empty())
    {
        return false;
    }
    let Some(tools) = agent["tools"].as_object() else {
        return false;
    };
    ["read", "write", "edit", "bash", "task", "webfetch"]
        .iter()
        .all(|name| tools.contains_key(*name))
        && tools.values().all(|v| v == false)
        && agent["permission"].as_array().is_some_and(|rules| {
            rules.last().is_some()
                && rules
                    .iter()
                    .rev()
                    .find(|r| r["permission"] != "external_directory")
                    .is_some_and(|r| {
                        r["permission"] == "*" && r["pattern"] == "*" && r["action"] == "deny"
                    })
        })
}

// Never let a recent/default free model receive project data when the
// operator approved a different, signed-in provider. Ambiguity is an error.
fn oauth_backend(text: &str) -> Option<&'static str> {
    if oauth_listing(text) != Some(true) {
        return None;
    }
    let mut rows = text
        .lines()
        .filter(|line| line.trim_start().starts_with(['●', '◆', '│']) && line.contains("oauth"));
    let row = rows.next()?;
    if rows.next().is_some() {
        return None;
    }
    match row.split_whitespace().nth(1)? {
        "OpenAI" => Some("openai"),
        "Anthropic" => Some("anthropic"),
        "Google" => Some("google"),
        "GitHub" if row.split_whitespace().nth(2) == Some("Copilot") => Some("github-copilot"),
        _ => None,
    }
}

fn prep(cwd: &Path, binary: &Path, backend: &str, cancel: &AtomicBool) -> Result<(), String> {
    // v2 changed the permission dialect. Never silently use v1 settings there.
    if !version_probe(binary, cwd, cancel).is_some_and(|v| v.starts_with("1.")) {
        return Err(REVIEW.into());
    }
    let config = json!({"enabled_providers":[backend],"agent":{"pigeon":{"mode":"primary","description":"Pigeon source review, no tools","permission":{"*":"deny"}}},"permission":{"*":"deny"},"share":"disabled","snapshot":false,"autoupdate":false});
    fs::write(cwd.join("opencode.json"), config.to_string()).map_err(|_| REVIEW)?;
    let debug = guard::run(
        binary,
        &["--pure", "debug", "agent", "pigeon"],
        "",
        cwd,
        12,
        cancel,
    )?;
    if !debug.success
        || !approved_toolset(&serde_json::from_str(&debug.stdout).map_err(|_| REVIEW)?)
    {
        return Err(REVIEW.into());
    }
    Ok(())
}

fn sessions_from_list(text: &str, project: &Path) -> Result<Vec<Session>, String> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<Value> = serde_json::from_str(text).map_err(|_| UNAVAILABLE)?;
    let mut sessions = Vec::new();
    for row in rows.into_iter().take(100) {
        let (Some(directory), Some(id), Some(updated)) = (
            row["directory"].as_str(),
            row["id"].as_str(),
            row["updated"].as_u64(),
        ) else {
            continue;
        };
        if Path::new(directory) != project
            || !id.starts_with("ses_")
            || id.len() > 128
            || id.len() < 5
            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            continue;
        }
        // A recent record does not imply a live worker. The list command does
        // not expose activity, so never manufacture a running status.
        sessions.push(Session {
            id: guard::handle(NAME, project, id),
            project: directory.into(),
            state: "recent".into(),
            at: updated / 1000,
        });
    }
    Ok(sessions)
}
fn list(
    binary: &Path,
    project: &Path,
    cwd: &Path,
    cancel: &AtomicBool,
) -> Result<Vec<Session>, String> {
    let out = guard::run(
        binary,
        &[
            "--pure",
            "session",
            "list",
            "--max-count",
            "100",
            "--format",
            "json",
        ],
        "",
        cwd,
        10,
        cancel,
    )?;
    if !out.success {
        return Err(UNAVAILABLE.into());
    }
    sessions_from_list(&out.stdout, project)
}

fn answer(lines: &str) -> Result<String, String> {
    let mut answer = String::new();
    let mut started = false;
    let mut finished = false;
    let mut sid = None;
    for line in lines.lines() {
        let value: Value = serde_json::from_str(line).map_err(|_| UNAVAILABLE)?;
        let id = value["sessionID"]
            .as_str()
            .filter(|s| s.starts_with("ses_") && s.len() <= 128)
            .ok_or(UNAVAILABLE)?;
        if finished || sid.get_or_insert_with(|| id.to_owned()) != id {
            return Err(UNAVAILABLE.into());
        }
        match value["type"].as_str() {
            Some("step_start") if !started => started = true,
            Some("text") if started => {
                answer.push_str(value["part"]["text"].as_str().ok_or(UNAVAILABLE)?)
            }
            Some("step_finish") if started && value["part"]["reason"] == "stop" => finished = true,
            _ => return Err(UNAVAILABLE.into()),
        }
    }
    if !finished || answer.trim().is_empty() || answer.len() > 8192 || answer.contains('\0') {
        return Err(UNAVAILABLE.into());
    }
    guard::answer(&Value::String(answer))
}

pub(super) fn absent(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

pub(super) fn unconfigured(dir: &Path, name: &str) -> bool {
    // Restricted runners may mount empty, read-only metadata in a temp
    // parent. No HEAD, config, hooks or project metadata may be present.
    let git = dir.join(name);
    absent(&git)
        || (fs::symlink_metadata(&git).is_ok_and(|m| m.is_dir() && m.permissions().readonly())
            && fs::read_dir(&git).is_ok_and(|mut files| files.next().is_none()))
}

// No inherited project or plugin settings; allow OpenCode's own empty
// first-run config. Never open the vendor auth store.
fn standard_profile(home: &Path, scratch: &Path) -> bool {
    if !absent(&home.join(".opencode/agents"))
        || !absent(&home.join(".opencode/plugins"))
        || !absent(&home.join(".opencode/tools"))
        || !absent(Path::new("/etc/opencode"))
        || !absent(Path::new("/Library/Application Support/opencode"))
        || scratch.ancestors().skip(1).any(|p| {
            !unconfigured(p, ".git")
                || [
                    "opencode.json",
                    "opencode.jsonc",
                    ".opencode",
                    "AGENTS.md",
                    "CLAUDE.md",
                ]
                .iter()
                .any(|n| !absent(&p.join(n)))
        })
    {
        return false;
    }
    let dir = home.join(".config/opencode");
    if absent(&dir) {
        return true;
    }
    if fs::canonicalize(&dir).ok().as_deref() != Some(dir.as_path()) {
        return false;
    }
    let Ok(mut entries) = fs::read_dir(&dir) else {
        return false;
    };
    entries.all(|entry| {
        let Ok(e) = entry else { return false };
        match e.file_name().to_str() {
            Some(".gitignore") => true,
            Some("opencode.jsonc" | "opencode.json") => {
                e.file_type().is_ok_and(|k| k.is_file())
                    && e.metadata().is_ok_and(|m| m.len() <= 256)
                    && fs::read_to_string(e.path())
                        .ok()
                        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                        .is_some_and(|v| {
                            v == json!({})
                                || v == json!({"$schema":"https://opencode.ai/config.json"})
                        })
            }
            _ => false,
        }
    })
}

impl Provider for Adapter {
    fn detect(&self) -> Readiness {
        let binary = guard::executable(NAME);
        let mut d = Readiness {
            id: NAME.into(),
            installed: binary.is_some(),
            version: None,
            signed_in: None,
            sign_in: "opencode auth login".into(),
            approval_only: true,
        };
        if let (Some(path), Ok(dir)) = (binary, guard::workspace()) {
            let cancel = AtomicBool::new(false);
            d.version = version_probe(&path, dir.path(), &cancel);
            if d.version.is_some()
                && env::home_dir().is_some_and(|h| standard_profile(&h, dir.path()))
                && let Ok(out) = guard::run(
                    &path,
                    &["--pure", "auth", "list"],
                    "",
                    dir.path(),
                    6,
                    &cancel,
                )
                && out.success
            {
                d.signed_in = oauth_listing(&out.stdout);
            }
        }
        d
    }
    fn sessions(&self, project: &Path) -> Result<Vec<Session>, String> {
        let dir = guard::workspace()?;
        if !standard_profile(&env::home_dir().ok_or(UNAVAILABLE)?, dir.path()) {
            return Err(REVIEW.into());
        }
        list(
            &guard::executable(NAME).ok_or(UNAVAILABLE)?,
            project,
            dir.path(),
            &AtomicBool::new(false),
        )
    }
    fn ask_with_context(
        &self,
        project: &Path,
        question: &str,
        session_id: Option<&str>,
        cancel: &AtomicBool,
        board: bool,
        context: &super::RoomContext,
    ) -> Result<String, String> {
        if cancel.load(Ordering::Acquire) {
            return Err("cancelled".into());
        }
        let binary = guard::executable(NAME).ok_or(UNAVAILABLE)?;
        let dir = guard::workspace()?;
        let home = env::home_dir().ok_or(UNAVAILABLE)?;
        if !standard_profile(&home, dir.path()) {
            return Err(REVIEW.into());
        }
        let auth = guard::run(
            &binary,
            &["--pure", "auth", "list"],
            "",
            dir.path(),
            6,
            cancel,
        )?;
        if !auth.success || oauth_listing(&auth.stdout) != Some(true) {
            return Err("OpenCode OAuth login is unverified; use opencode auth login".into());
        }
        let prompt = if let Some(id) = session_id {
            guard::session_prompt(list(&binary, project, dir.path(), cancel)?, id, question)?
        } else if board {
            guard::board_prompt(project, question)?
        } else {
            guard::room_prompt(project, question, context)?
        };
        let backend = oauth_backend(&auth.stdout)
            .ok_or("OpenCode OAuth provider is ambiguous or unsupported")?;
        prep(dir.path(), &binary, backend, cancel)?;
        if !standard_profile(&home, dir.path()) {
            return Err(REVIEW.into());
        }
        let out = guard::run(
            &binary,
            &[
                "--pure",
                "run",
                "--format",
                "json",
                "--agent",
                "pigeon",
                "--title",
                "Pigeon private review",
            ],
            &prompt,
            dir.path(),
            80,
            cancel,
        )?;
        if !out.success || !out.stderr.trim().is_empty() {
            return Err(UNAVAILABLE.into());
        }
        answer(&out.stdout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_oauth_inventory_not_keys() {
        assert_eq!(
            oauth_listing("┌  Credentials\n│\n└  0 credentials\n"),
            Some(false)
        );
        assert_eq!(
            oauth_listing("●  Vendor \x1b[90moauth\x1b[0m\n└  1 credential\n"),
            Some(true)
        );
        assert_eq!(oauth_listing("●  Vendor api\n└  1 credential\n"), None);
        assert_eq!(oauth_listing("●  Vendor oauth\n└  0 credentials\n"), None);
        assert_eq!(
            oauth_backend("●  OpenAI \x1b[90moauth\x1b[0m\n└  1 credential"),
            Some("openai")
        );
        assert_eq!(
            oauth_backend("●  OpenAI oauth\n●  Google oauth\n└  2 credentials"),
            None
        );
        assert_eq!(version("1.19.6\n"), Some("1.19.6".into()));
        assert_eq!(version("1.19.6\nsecret"), None);
    }
    #[test]
    fn no_mixed_projects_or_titles() {
        let input = r#"[{"id":"ses_ab","directory":"/chosen","title":"hidden","updated":12100},{"id":"ses_no","directory":"/other","updated":8888}]"#;
        let sessions = sessions_from_list(input, Path::new("/chosen")).unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].at, 12);
        assert_ne!(sessions[0].id, "ses_ab");
        assert!(guard::session_prompt(sessions.clone(), "ses_ab", "body").is_err());
        let owner = guard::session_prompt(sessions.clone(), &sessions[0].id, "body").unwrap();
        assert!(!owner.contains("hidden"));
    }
    #[test]
    fn reject_tool_and_partial_responses() {
        let msg = |kind: &str| {
            json!({"type":kind,"sessionID":"ses_ab","part":{"text":"answer","reason":"stop"}})
                .to_string()
        };
        let ok = [msg("step_start"), msg("text"), msg("step_finish")].join("\n");
        assert_eq!(answer(&ok).unwrap(), "answer");
        assert!(answer(&ok.replace("text", "tool_use")).is_err());
        assert!(answer(&msg("text")).is_err());
        assert!(answer(&(ok + "\n{}")).is_err());
    }
    #[test]
    fn require_closed_tool_inventory() {
        let mut agent = json!({"name":"pigeon","description":"Pigeon source review, no tools","native":false,"mode":"primary","options":{},"permission":[{"permission":"*","pattern":"*","action":"deny"}],"tools":{"read":false,"write":false,"edit":false,"bash":false,"task":false,"webfetch":false}});
        assert!(approved_toolset(&agent));
        agent["tools"]["plugin"] = json!(true);
        assert!(!approved_toolset(&agent));
        agent["tools"]["plugin"] = json!(false);
        agent["permission"][0]["action"] = json!("allow");
        assert!(!approved_toolset(&agent));
    }
}
