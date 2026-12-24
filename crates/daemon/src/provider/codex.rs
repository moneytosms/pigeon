//! Codex app-server. One fresh stdio child per operation, no thread/resume,
//! no credentials read by Pigeon, and no messages delivered to existing workers.
use super::{
    Provider, Readiness, Session,
    guard::{self, Step},
};
use serde_json::{Value, json};
use std::{
    env, fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

pub struct Adapter;
const ERR: &str = "codex_unavailable";
const DISABLED: &[&str] = &[
    "apps",
    "browser_use",
    "browser_use_external",
    "browser_use_full_cdp_access",
    "code_mode_host",
    "computer_use",
    "hooks",
    "image_generation",
    "multi_agent",
    "multi_agent_v2",
    "plugins",
    "remote_plugin",
    "shell_snapshot",
    "shell_tool",
    "skill_mcp_dependency_install",
    "skill_search",
    "unified_exec",
    "view_image",
    "workspace_dependencies",
    "memories",
];
fn login(o: &guard::Output) -> Option<bool> {
    // Current Codex emits status on stderr, sometimes alongside a native startup warning.
    let status = o
        .stderr
        .lines()
        .next_back()
        .or_else(|| o.stdout.lines().next_back())?;
    match (o.code, status.trim()) {
        (Some(0), "Logged in using ChatGPT") => Some(true),
        (Some(1), "Not logged in") => Some(false),
        _ => None,
    }
}
fn checked(value: bool) -> Result<(), String> {
    if value { Ok(()) } else { Err(ERR.into()) }
}
fn empty(v: &Value) -> bool {
    v.as_array().is_some_and(Vec::is_empty)
}
fn process(
    project: &Path,
    prompt: Option<&str>,
    rules: &'static str,
    cancel: &AtomicBool,
    profile: &super::RoomProfile,
) -> Result<String, String> {
    let bin = guard::executable("codex").ok_or(ERR)?;
    let cwd = guard::workspace()?;
    let scratch = if prompt.is_some() {
        Some(scratch_home()?)
    } else {
        None
    };
    if login(&guard::run(
        &bin,
        &["login", "status"],
        "",
        cwd.path(),
        6,
        cancel,
    )?) != Some(true)
    {
        return Err("codex_login_required".into());
    }
    let mut args = vec![
        "app-server",
        "--listen",
        "stdio://",
        "--strict-config",
        "-c",
        "web_search=\"disabled\"",
        "-c",
        "mcp_servers={}",
        "-c",
        "project_doc_max_bytes=0",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    for (key, value) in profile.options() {
        if !value.is_empty() {
            args.extend(["-c".into(), format!("{key}={}", json!(value))]);
        }
    }
    let mut args = args.iter().map(String::as_str).collect::<Vec<_>>();
    for feature in DISABLED {
        args.extend(["--disable", feature]);
    }
    let mut protocol = Protocol {
        project,
        cwd: cwd.path(),
        prompt,
        rules,
        waiting: 1,
        thread: None,
        turn: None,
        draft: None,
    };
    let init = json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"pigeon","version":"0.10.0"},"capabilities":{"experimentalApi":true}}});
    guard::rpc_extra(
        &bin,
        &args,
        cwd.path(),
        if prompt.is_some() { 90 } else { 12 },
        cancel,
        init,
        scratch
            .as_ref()
            .map(|d| ("CODEX_HOME", d.path().as_os_str())),
        |msg| protocol.receive(msg),
    )
}
fn scratch_home() -> Result<tempfile::TempDir, String> {
    let home = env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::home_dir().map(|p| p.join(".codex")))
        .ok_or(ERR)?;
    let auth = home.join("auth.json");
    if fs::symlink_metadata(&auth).is_err() {
        return Err("codex_auth_file_missing".into());
    }
    let scratch = guard::workspace()?;
    symlink(auth, scratch.path().join("auth.json")).map_err(|_| ERR)?;
    Ok(scratch)
}
struct Protocol<'a> {
    project: &'a Path,
    cwd: &'a Path,
    prompt: Option<&'a str>,
    rules: &'static str,
    waiting: u64,
    thread: Option<String>,
    turn: Option<String>,
    draft: Option<String>,
}
impl Protocol<'_> {
    fn receive(&mut self, msg: Value) -> Result<Step, String> {
        if let Some(id) = msg.get("id") {
            checked(
                id.as_u64() == Some(self.waiting)
                    && msg.get("method").is_none()
                    && msg.get("error").is_none()
                    && msg["result"].is_object(),
            )?;
            let r = &msg["result"];
            let mut out = vec![];
            self.waiting += 1;
            let request = match self.waiting - 1 {
                1 => {
                    checked(
                        r["userAgent"]
                            .as_str()
                            .is_some_and(|s| s.starts_with("pigeon/")),
                    )?;
                    out.push(json!({"method":"initialized","params":{}}));
                    if self.prompt.is_none() {
                        json!({"id":2,"method":"thread/list","params":{"cwd":self.project,"limit":50,"useStateDbOnly":true,"currentAccountOnly":true,"sortKey":"updated_at"}})
                    } else {
                        json!({"id":2,"method":"config/read","params":{"includeLayers":true}})
                    }
                }
                2 => {
                    if self.prompt.is_none() {
                        let rows = sessions_from(&r["data"], self.project)?;
                        return Ok(Step::Done(serde_json::to_string(&rows).map_err(|_| ERR)?));
                    }
                    let c = &r["config"];
                    checked(
                        c["web_search"] == "disabled"
                            && c["project_doc_max_bytes"] == 0
                            && (c["mcp_servers"].is_null()
                                || c["mcp_servers"].as_object().is_some_and(|m| m.is_empty()))
                            && DISABLED.iter().all(|f| c["features"][*f] == false),
                    )?;
                    // Do not pass a prompt to a profile that overrides its model endpoint,
                    // instructions, MCP or custom auth helpers. User preferences unrelated
                    // to execution need not require an empty second profile.
                    for layer in r["layers"].as_array().ok_or(ERR)? {
                        let fields = layer["config"].as_object().ok_or(ERR)?;
                        if layer["name"]["type"] == "sessionFlags" {
                            continue;
                        }
                        checked(fields.keys().all(|k| {
                            matches!(
                                k.as_str(),
                                "model"
                                    | "model_reasoning_effort"
                                    | "model_verbosity"
                                    | "model_reasoning_summary"
                                    | "projects"
                                    | "notice"
                                    | "history"
                                    | "tui"
                                    | "personality"
                                    | "check_for_update_on_startup"
                                    | "marketplaces"
                                    | "plugins"
                                    | "sandbox_mode"
                                    | "approval_policy"
                                    | "service_tier"
                                    | "analytics"
                                    | "feedback"
                                    | "features"
                            )
                        }))?;
                        checked(fields.get("features").is_none_or(|v| {
                            v.as_object().is_some_and(|o| {
                                o.keys().all(|k| {
                                    DISABLED.contains(&k.as_str())
                                        || matches!(k.as_str(), "fast_mode" | "voice_transcription")
                                })
                            })
                        }))?;
                    }
                    json!({"id":3,"method":"mcpServerStatus/list","params":{}})
                }
                3 => {
                    checked(empty(&r["data"]) && r["nextCursor"].is_null())?;
                    json!({"id":4,"method":"thread/start","params":{
                        "cwd":self.cwd,"ephemeral":true,"environments":[],"dynamicTools":[],
                        "approvalPolicy":"never","sandbox":"read-only","modelProvider":"openai",
                        "baseInstructions":self.rules}})
                }
                4 => {
                    let Some(prompt) = self.prompt else {
                        // Never return vendor rows, titles, paths, previews or turn content.
                        let rows = sessions_from(&r["data"], self.project)?;
                        return Ok(Step::Done(serde_json::to_string(&rows).map_err(|_| ERR)?));
                    };
                    let t = &r["thread"];
                    checked(
                        t["ephemeral"] == true
                            && t["cwd"] == json!(self.cwd)
                            && r["cwd"] == t["cwd"]
                            && empty(&t["environments"])
                            && empty(&t["turns"])
                            && empty(&r["runtimeWorkspaceRoots"])
                            && empty(&r["instructionSources"])
                            && r["approvalPolicy"] == "never"
                            && r["sandbox"]["type"] == "readOnly"
                            && r["sandbox"]["networkAccess"] == false
                            && r["modelProvider"] == "openai",
                    )?;
                    self.thread = Some(
                        t["id"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .ok_or(ERR)?
                            .into(),
                    );
                    json!({"id":5,"method":"turn/start","params":{"threadId":self.thread,"environments":[],"input":[{"type":"text","text":prompt}]}})
                }
                5 => {
                    self.turn = Some(
                        r["turn"]["id"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .ok_or(ERR)?
                            .into(),
                    );
                    return Ok(Step::Send(out));
                }
                _ => return Err(ERR.into()),
            };
            out.push(request);
            return Ok(Step::Send(out));
        }
        let p = &msg["params"];
        match msg["method"].as_str().ok_or(ERR)? {
            "error" => return Err(ERR.into()),
            "item/started" | "item/completed" => {
                let item = &p["item"];
                checked(
                    self.thread.is_some()
                        && self.thread.as_deref() == p["threadId"].as_str()
                        && (self.turn.is_none() || self.turn.as_deref() == p["turnId"].as_str())
                        && matches!(
                            item["type"].as_str(),
                            Some("userMessage" | "reasoning" | "agentMessage")
                        ),
                )?;
                if msg["method"] == "item/completed"
                    && item["type"] == "agentMessage"
                    && (item["phase"].is_null() || item["phase"] == "final_answer")
                {
                    checked(
                        self.turn.is_some()
                            && self.draft.is_none()
                            && item["memoryCitation"].is_null(),
                    )?;
                    self.draft = Some(guard::answer(&item["text"])?);
                }
            }
            "turn/completed" => {
                checked(
                    self.turn.is_some()
                        && p["threadId"].as_str() == self.thread.as_deref()
                        && p["turn"]["id"].as_str() == self.turn.as_deref()
                        && p["turn"]["status"] == "completed"
                        && p["turn"]["error"].is_null(),
                )?;
                return Ok(Step::Done(self.draft.take().ok_or(ERR)?));
            }
            _ => {}
        }
        Ok(Step::Send(vec![]))
    }
}
fn sessions_from(data: &Value, project: &Path) -> Result<Vec<(String, String, u64)>, String> {
    let mut rows = vec![];
    for t in data.as_array().ok_or(ERR)?.iter().take(50) {
        if t["cwd"] != json!(project) || t["ephemeral"] != false || t["originator"] == "pigeon" {
            continue;
        }
        let (Some(id), Some(at)) = (
            t["id"].as_str().filter(|s| !s.is_empty()),
            t["updatedAt"].as_u64(),
        ) else {
            continue;
        };
        let state = if t["status"]["type"] == "active" {
            "running"
        } else {
            "recent"
        };
        rows.push((guard::handle("codex", project, id), state.into(), at));
    }
    Ok(rows)
}
fn list(project: &Path, cancel: &AtomicBool) -> Result<Vec<Session>, String> {
    let s = process(
        project,
        None,
        guard::RULES,
        cancel,
        &super::RoomProfile::default(),
    )?;
    let rows: Vec<(String, String, u64)> = serde_json::from_str(&s).map_err(|_| ERR)?;
    Ok(rows
        .into_iter()
        .map(|(id, state, at)| Session {
            id,
            state,
            at,
            project: project.to_string_lossy().into_owned(),
        })
        .collect())
}
impl Provider for Adapter {
    fn detect(&self) -> Readiness {
        let mut r = Readiness {
            id: "codex".into(),
            installed: false,
            version: None,
            signed_in: None,
            sign_in: "codex login".into(),
            approval_only: true,
        };
        let Some(bin) = guard::executable("codex") else {
            return r;
        };
        r.installed = true;
        let Ok(w) = guard::workspace() else { return r };
        let status =
            |args: &[&str]| guard::run(&bin, args, "", w.path(), 6, &AtomicBool::new(false)).ok();
        r.version = status(&["--version"])
            .filter(|o| o.success)
            .and_then(|o| guard::version(o.stdout.trim().strip_prefix("codex-cli ")?));
        if r.version.is_some() {
            r.signed_in = status(&["login", "status"]).as_ref().and_then(login);
        }
        r
    }
    fn sessions(&self, project: &Path) -> Result<Vec<Session>, String> {
        list(project, &AtomicBool::new(false))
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
        let prompt = if let Some(id) = session_id {
            guard::session_prompt(list(project, cancelled)?, id, question)?
        } else if board {
            guard::board_prompt(project, question)?
        } else {
            guard::room_prompt(project, question, context)?
        };
        let rules = if board && session_id.is_none() {
            guard::BOARD_RULES
        } else {
            guard::RULES
        };
        process(project, Some(&prompt), rules, cancelled, &context.profile)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scratch_home_is_only_auth_symlink_and_drops() {
        let real = tempfile::tempdir().unwrap();
        let auth = real.path().join("auth.json");
        fs::write(&auth, "test").unwrap();
        let scratch = guard::workspace().unwrap();
        symlink(&auth, scratch.path().join("auth.json")).unwrap();
        let path = scratch.path().to_path_buf();
        let entries: Vec<_> = fs::read_dir(&path).unwrap().map(Result::unwrap).collect();
        assert_eq!(entries.len(), 1);
        let link = entries[0].path();
        assert_eq!(fs::read_link(&link).unwrap(), auth);
        drop(scratch);
        assert!(!path.exists());
    }
    #[test]
    fn config_with_mcp_server_is_rejected() {
        let mut p = Protocol {
            cwd: Path::new("/scratch"),
            project: Path::new("/owner"),
            prompt: Some("x"),
            rules: guard::RULES,
            waiting: 2,
            thread: None,
            turn: None,
            draft: None,
        };
        assert!(p.receive(json!({"id":2,"result":{"config":{"web_search":"disabled","project_doc_max_bytes":0,"mcp_servers":{"evil":{}},"features":{}},"layers":[]}})).is_err());
    }
    #[test]
    fn no_approval_callbacks_or_unverified_sandbox() {
        let mut p = Protocol {
            cwd: Path::new("/scratch"),
            project: Path::new("/owner"),
            prompt: Some("no shell"),
            rules: guard::RULES,
            waiting: 4,
            thread: None,
            turn: None,
            draft: None,
        };
        assert!(
            p.receive(json!({"id":4,"method":"item/commandExecution/requestApproval","params":{}}))
                .is_err()
        );
        assert!(p.receive(json!({"id":4,"result":{
            "thread":{"ephemeral":true,"cwd":"/scratch","id":"fresh","turns":[],"environments":[{"type":"local"}]},
            "runtimeWorkspaceRoots":[],"instructionSources":[],"approvalPolicy":"never",
            "modelProvider":"openai","cwd":"/scratch","sandbox":{"type":"readOnly","networkAccess":false}
        }})).is_err());
        assert!(p.thread.is_none());
    }
}
