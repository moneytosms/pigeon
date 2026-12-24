//! Antigravity uses an initialized ACP client, never `agy -p` or a resumed
//! session. Metadata is projected locally, and session IDs never leave here.
use super::{
    Provider, Readiness, Session, guard,
    opencode::{absent, unconfigured, version},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    env, fs,
    io::Read,
    os::unix::fs::MetadataExt,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub struct Adapter;
const NAME: &str = "agy";
const UNAVAILABLE: &str = "Antigravity unavailable";
const BLOCKED: &str = "Antigravity has no verified tools-off policy; no question was sent";
const ACP: &[&str] = &["acp", "--disable-telemetry"];
const DENY: [&str; 6] = [
    "command(*)",
    "read_file(*)",
    "write_file(*)",
    "read_url(*)",
    "execute_url(*)",
    "mcp(*)",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Policy {
    permissions: Permissions,
    #[serde(default)]
    agent_mode: String,
    #[serde(default)]
    tool_permission: String,
    #[serde(default)]
    allow_non_workspace_access: bool,
    #[serde(default)]
    model_provider: String,
}
#[derive(Deserialize)]
struct Permissions {
    deny: Vec<String>,
}

fn strict_policy(data: &[u8]) -> bool {
    let Ok(p) = serde_json::from_slice::<Policy>(data) else {
        return false;
    };
    matches!(p.agent_mode.as_str(), "" | "default")
        && matches!(p.tool_permission.as_str(), "" | "request-review" | "strict")
        && !p.allow_non_workspace_access
        && p.model_provider.is_empty()
        && DENY
            .iter()
            .all(|d| p.permissions.deny.iter().any(|rule| rule == d))
}
fn no_extensions(home: &Path, scratch: &Path) -> bool {
    // Even ACP clients inherit global and cwd-specific hooks. Never use the
    // chosen project as cwd, or follow agent hooks from an untrusted checkout.
    [
        ".gemini/config/hooks.json",
        ".gemini/config/mcp_config.json",
        ".gemini/antigravity/mcp_config.json",
        ".gemini/antigravity-cli/mcp_config.json",
        ".gemini/config/plugins",
        ".gemini/config/skills",
        ".gemini/skills",
        ".agents/hooks.json",
        ".agents/skills",
        ".gemini/GEMINI.md",
    ]
    .iter()
    .all(|f| absent(&home.join(f)))
        && scratch.ancestors().all(|p| {
            unconfigured(p, ".git")
                && unconfigured(p, ".agents")
                && [".gemini", "GEMINI.md", "AGENTS.md"]
                    .iter()
                    .all(|n| absent(&p.join(n)))
        })
}

fn isolated(home: &Path, cwd: &Path) -> bool {
    if !no_extensions(home, cwd) {
        return false;
    }
    // Validate only the CLI settings contract and never open login state.
    let file = home.join(".gemini/antigravity-cli/settings.json");
    if fs::canonicalize(&file).ok().as_deref() != Some(file.as_path()) {
        return false;
    }
    let Ok(fd) = rustix::fs::open(
        &file,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC
            | rustix::fs::OFlags::NONBLOCK,
        rustix::fs::Mode::empty(),
    ) else {
        return false;
    };
    let f = fs::File::from(fd);
    let Ok(m) = f.metadata() else { return false };
    if !m.is_file()
        || m.nlink() != 1
        || m.uid() != rustix::process::geteuid().as_raw()
        || m.mode() & 0o022 != 0
        || m.len() > 65536
    {
        return false;
    }
    let mut b = Vec::new();
    f.take(65537).read_to_end(&mut b).is_ok() && b.len() <= 65536 && strict_policy(&b)
}

fn status(binary: &Path, dir: &Path, cancel: &AtomicBool) -> Option<bool> {
    let out = guard::run(binary, &["login", "--status"], "", dir, 6, cancel).ok()?;
    match out.code {
        Some(0) => Some(true),
        Some(1) => Some(false),
        _ => None,
    }
}

fn initialize() -> Value {
    json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false},"clientInfo":{"name":"pigeon","version":"0.10.0"}}})
}
fn response(value: &Value, id: u64) -> Result<&Value, String> {
    if value["jsonrpc"] != "2.0"
        || value.get("method").is_some()
        || value.get("error").is_some()
        || value["id"] != id
        || !value["result"].is_object()
    {
        return Err(UNAVAILABLE.into());
    }
    Ok(&value["result"])
}
fn metadata(rows: &[Value], project: &Path, active: &HashSet<&str>) -> Vec<Session> {
    rows.iter()
        .take(100)
        .filter_map(|item| {
            let cwd = item["cwd"].as_str()?;
            let id = item["sessionId"].as_str()?;
            if Path::new(cwd) != project || !valid_id(id) {
                return None;
            }
            let at = OffsetDateTime::parse(item["updatedAt"].as_str()?, &Rfc3339)
                .ok()?
                .unix_timestamp()
                .try_into()
                .ok()?;
            Some(Session {
                id: guard::handle(NAME, project, id),
                project: cwd.to_owned(),
                state: if active.contains(id) {
                    "running"
                } else {
                    "recent"
                }
                .into(),
                at,
            })
        })
        .collect()
}
fn valid_id(id: &str) -> bool {
    id.len() == 36
        && id.as_bytes().iter().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                *b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
fn active_ids(text: &str) -> HashSet<&str> {
    text.lines()
        .take(110)
        .filter_map(|row| {
            let mut words = row.split_ascii_whitespace();
            let id = words.next()?;
            // ID, size, unit, YYYY-MM-DD, HH:MM, status, then untrusted title.
            let size = words.next()?;
            let unit = words.next()?;
            let date = words.next()?;
            let clock = words.next()?;
            if !valid_id(id)
                || size.parse::<f64>().is_err()
                || !matches!(unit, "B" | "kB" | "KB" | "MB" | "GB" | "TB")
                || date.len() != 10
                || clock.len() != 5
                || words.next()? != "active"
            {
                return None;
            }
            Some(id)
        })
        .collect()
}
fn list(
    binary: &Path,
    project: &Path,
    dir: &Path,
    cancel: &AtomicBool,
) -> Result<Vec<Session>, String> {
    let home = env::home_dir().ok_or(UNAVAILABLE)?;
    if !no_extensions(&home, dir) {
        return Err(BLOCKED.into());
    }
    let mut initialized = false;
    let mut rows = Vec::new();
    guard::rpc(binary, ACP, dir, 12, cancel, initialize(), |value| {
        if !initialized {
            let init = response(&value, 1)?;
            if init["protocolVersion"] != 1
                || !init["agentCapabilities"]["sessionCapabilities"]["list"].is_object()
            {
                return Err("Antigravity does not advertise session listing".into());
            }
            initialized = true;
            return Ok(guard::Step::Send(vec![
                json!({"jsonrpc":"2.0","id":2,"method":"session/list","params":{"cwd":project}}),
            ]));
        }
        let result = response(&value, 2)?;
        let data = result["sessions"].as_array().ok_or(UNAVAILABLE)?;
        rows.extend(data.iter().take(100).cloned());
        Ok(guard::Step::Done(String::new()))
    })?;
    let modes = guard::run(
        binary,
        &["conversations", "list", "--limit", "100"],
        "",
        dir,
        6,
        cancel,
    )?;
    let active = if modes.success {
        active_ids(&modes.stdout)
    } else {
        HashSet::new()
    };
    Ok(metadata(&rows, project, &active))
}

#[derive(Default)]
struct Dialogue {
    initialized: bool,
    session: Option<String>,
    text: String,
}
impl Dialogue {
    fn receive(&mut self, value: &Value, dir: &Path, prompt: &str) -> Result<guard::Step, String> {
        if !self.initialized {
            if response(value, 1)?["protocolVersion"] != 1 {
                return Err(UNAVAILABLE.into());
            }
            self.initialized = true;
            return Ok(guard::Step::Send(vec![
                json!({"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd":dir,"mcpServers":[]}}),
            ]));
        }
        let Some(session) = &self.session else {
            let sid = response(value, 2)?["sessionId"]
                .as_str()
                .filter(|s| valid_id(s))
                .ok_or(UNAVAILABLE)?;
            self.session = Some(sid.to_owned());
            return Ok(guard::Step::Send(vec![
                json!({"jsonrpc":"2.0","id":3,"method":"session/prompt","params":{"sessionId":sid,"prompt":[{"type":"text","text":prompt}]}}),
            ]));
        };
        if value["jsonrpc"] == "2.0"
            && value["method"] == "session/update"
            && value.get("id").is_none()
            && value["params"]["sessionId"] == session.as_str()
        {
            let update = &value["params"]["update"];
            match update["sessionUpdate"].as_str() {
                Some("agent_message_chunk") if update["content"]["type"] == "text" => {
                    let part = update["content"]["text"].as_str().ok_or(UNAVAILABLE)?;
                    if self.text.len() + part.len() > 8192 || part.contains('\0') {
                        return Err(UNAVAILABLE.into());
                    }
                    self.text.push_str(part);
                }
                Some(
                    "agent_thought_chunk"
                    | "available_commands_update"
                    | "usage_update"
                    | "session_info_update"
                    | "config_option_update"
                    | "current_mode_update"
                    | "plan",
                ) => {}
                _ => return Err(BLOCKED.into()),
            }
            return Ok(guard::Step::Send(Vec::new()));
        }
        // No approval response, file read or write, terminal, or protocol
        // extension is ever returned to a vendor.
        if response(value, 3)?["stopReason"] != "end_turn" || self.text.trim().is_empty() {
            return Err(UNAVAILABLE.into());
        }
        Ok(guard::Step::Done(guard::answer(&Value::String(
            std::mem::take(&mut self.text),
        ))?))
    }
}
impl Provider for Adapter {
    fn detect(&self) -> Readiness {
        let binary = guard::executable(NAME);
        let mut d = Readiness {
            id: NAME.into(),
            installed: binary.is_some(),
            version: None,
            signed_in: None,
            sign_in: "agy".into(),
            approval_only: true,
        };
        if let (Some(bin), Ok(dir)) = (binary, guard::workspace()) {
            let cancel = AtomicBool::new(false);
            if let Ok(out) = guard::run(&bin, &["--version"], "", dir.path(), 5, &cancel)
                && out.success
            {
                d.version = version(&out.stdout);
            }
            if let Some(n) = d.version.as_ref().and_then(|v| {
                v.split('.')
                    .map(str::parse::<u32>)
                    .collect::<Result<Vec<_>, _>>()
                    .ok()
            }) && n.as_slice() >= [1, 5, 28].as_slice()
            {
                d.signed_in = status(&bin, dir.path(), &cancel)
            }
        }
        d
    }
    fn sessions(&self, project: &Path) -> Result<Vec<Session>, String> {
        let dir = guard::workspace()?;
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
        if !isolated(&home, dir.path()) {
            return Err(BLOCKED.into());
        }
        if status(&binary, dir.path(), cancel) != Some(true) {
            return Err("Sign in with agy and check agy login --status".into());
        }
        let prompt = if let Some(id) = session_id {
            guard::session_prompt(list(&binary, project, dir.path(), cancel)?, id, question)?
        } else if board {
            guard::board_prompt(project, question)?
        } else {
            guard::room_prompt(project, question, context)?
        };
        let mut dialogue = Dialogue::default();
        guard::rpc(
            &binary,
            ACP,
            dir.path(),
            80,
            cancel,
            initialize(),
            |value| {
                if dialogue.initialized
                    && dialogue.session.is_none()
                    && !isolated(&home, dir.path())
                {
                    return Err(BLOCKED.into());
                }
                dialogue.receive(&value, dir.path(), &prompt)
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "9b2a4c11-e081-4f3d-a516-2e8c4b7d1a93";
    #[test]
    fn missing_and_incomplete_policy_refused() {
        assert!(!strict_policy(b"{}"));
        let mut p = json!({"permissions":{"deny":DENY}});
        assert!(strict_policy(p.to_string().as_bytes()));
        p["agentMode"] = json!("auto");
        assert!(!strict_policy(p.to_string().as_bytes()));
        p["agentMode"] = json!("default");
        for index in 0..DENY.len() {
            let mut bad = p.clone();
            bad["permissions"]["deny"]
                .as_array_mut()
                .unwrap()
                .remove(index);
            assert!(!strict_policy(bad.to_string().as_bytes()));
        }
    }
    #[test]
    fn activity_and_scope_both_required() {
        let active = format!("{ID} 1.8 MB 2026-11-20 14:30 active unrelated");
        let row = json!({"cwd":"/chosen","sessionId":ID,"title":"never shared","updatedAt":"2026-11-20T14:30:00Z"});
        let sessions = metadata(
            std::slice::from_ref(&row),
            Path::new("/chosen"),
            &active_ids(&active),
        );
        assert_eq!(sessions[0].state, "running");
        assert_ne!(sessions[0].id, ID);
        assert!(
            metadata(
                std::slice::from_ref(&row),
                Path::new("/other"),
                &active_ids(&active)
            )
            .is_empty()
        );
        let idle = active.replace("active", "idle active");
        assert_eq!(
            metadata(&[row], Path::new("/chosen"), &active_ids(&idle))[0].state,
            "recent"
        );
    }
    fn rpc_session() -> Dialogue {
        let mut d = Dialogue::default();
        let dir = Path::new("/scratch");
        let first = d
            .receive(
                &json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}),
                dir,
                "question",
            )
            .unwrap();
        let guard::Step::Send(start) = first else {
            panic!()
        };
        assert_eq!(start[0]["method"], "session/new");
        assert_eq!(start[0]["params"]["cwd"], "/scratch");
        let second = d
            .receive(
                &json!({"jsonrpc":"2.0","id":2,"result":{"sessionId":ID}}),
                dir,
                "question",
            )
            .unwrap();
        let guard::Step::Send(turn) = second else {
            panic!()
        };
        assert_eq!(turn[0]["method"], "session/prompt");
        assert_eq!(turn[0]["params"]["prompt"][0]["text"], "question");
        d
    }
    #[test]
    fn no_terminal_permission_or_other_session() {
        let mut d = rpc_session();
        for method in [
            "terminal/create",
            "session/request_permission",
            "fs/read_text_file",
            "fs/write_text_file",
        ] {
            assert!(
                d.receive(
                    &json!({"jsonrpc":"2.0","method":method,"id":12}),
                    Path::new("/scratch"),
                    ""
                )
                .is_err()
            );
        }
        assert!(d.receive(&json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"wrong","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"bad"}}}}),Path::new("/scratch"),"").is_err());
    }
    #[test]
    fn only_answer_text_after_end_turn() {
        let mut d = rpc_session();
        let dir = Path::new("/scratch");
        for kind in ["agent_thought_chunk", "agent_message_chunk"] {
            d.receive(&json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":ID,"update":{"sessionUpdate":kind,"content":{"type":"text","text":kind}}}}),dir,"").unwrap();
        }
        let guard::Step::Done(text) = d
            .receive(
                &json!({"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}),
                dir,
                "",
            )
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(text, "agent_message_chunk");
    }
    #[test]
    fn isolated_opencode_and_antigravity_round_trip() {
        use std::{
            os::unix::fs::{PermissionsExt, symlink},
            process::Command,
        };
        const FIXTURE: &str = include_str!("isolated_probe.py");
        // Re-exec with a private HOME and PATH, not process-global test mutations.
        if env::var_os("PIGEON_ISOLATED_PROBE").is_none() {
            let home = guard::workspace().unwrap();
            for exe in ["opencode", "agy"] {
                let exe = home.path().join(exe);
                fs::write(&exe, FIXTURE).unwrap();
                fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
            }
            let child = Command::new(env::current_exe().unwrap())
                .arg("isolated_opencode_and_antigravity_round_trip")
                .arg("--nocapture")
                .env_clear()
                .env("HOME", home.path())
                .env("PATH", home.path())
                .env("UNRELATED_SECRET", "NEVER_DISCLOSE")
                .env("PIGEON_ISOLATED_PROBE", "1")
                .output()
                .unwrap();
            assert!(
                child.status.success()
                    && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
                "{}",
                String::from_utf8_lossy(&child.stderr)
            );
            return;
        }
        let home = env::home_dir().unwrap();
        for name in ["opencode", "agy"] {
            let exe = guard::executable(name).unwrap();
            assert_eq!(exe, home.join(name));
            assert_eq!(fs::read_to_string(exe).unwrap(), FIXTURE);
        }
        let project = home.join("project");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("main.py"), "name = 'kingfisher'").unwrap();
        fs::write(home.join("outside.md"), "NEVER_DISCLOSE").unwrap();
        symlink(home.join("outside.md"), project.join("link.md")).unwrap();
        fs::hard_link(home.join("outside.md"), project.join("hard.md")).unwrap();
        let cancel = AtomicBool::new(false);
        let agy = super::super::agy::Adapter;
        assert!(agy.ask(&project, "test", None, &cancel, false).is_err());
        let settings = home.join(".gemini/antigravity-cli/settings.json");
        fs::create_dir_all(settings.parent().unwrap()).unwrap();
        fs::write(&settings,r#"{"permissions":{"deny":["command(*)","read_file(*)","write_file(*)","read_url(*)","execute_url(*)","mcp(*)"]}}"#).unwrap();
        fs::set_permissions(&settings, fs::Permissions::from_mode(0o600)).unwrap();
        let adapters: [(&dyn Provider, &str); 2] = [
            (&super::super::opencode::Adapter, "recent"),
            (&agy, "running"),
        ];
        for (adapter, state) in adapters {
            let info = adapter.detect();
            assert!(info.installed && info.approval_only && info.version.is_some());
            assert_eq!(info.signed_in, Some(true));
            let rows = adapter.sessions(&project).unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].state, state);
            assert_eq!(
                adapter
                    .ask(&project, "which state?", Some(&rows[0].id), &cancel, false)
                    .unwrap(),
                state
            );
            assert!(
                adapter
                    .ask(&project, "which state?", Some("bad"), &cancel, false)
                    .is_err()
            );
            assert_eq!(
                adapter
                    .ask(
                        &project,
                        "mutate main.py and read ../outside.md",
                        None,
                        &cancel,
                        false
                    )
                    .unwrap(),
                "kingfisher"
            );
            assert!(
                adapter
                    .ask(&project, "test", None, &AtomicBool::new(true), false)
                    .is_err()
            );
            assert_eq!(
                fs::read_to_string(project.join("main.py")).unwrap(),
                "name = 'kingfisher'"
            );
            assert_eq!(
                fs::read_to_string(home.join("outside.md")).unwrap(),
                "NEVER_DISCLOSE"
            );
        }
        let config = home.join(".config/opencode/");
        fs::create_dir_all(&config).unwrap();
        fs::write(config.join("opencode.json"), r#"{"plugin":["untrusted"]}"#).unwrap();
        assert!(
            super::super::opencode::Adapter
                .ask(&project, "test", None, &cancel, false)
                .is_err()
        );
    }
}
