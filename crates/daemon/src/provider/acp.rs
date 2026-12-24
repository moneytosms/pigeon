//! Known Agent Client Protocol (ACP) agents behind one generic, approval-only
//! client. The catalog is fixed in source: an agent is a binary name and an
//! argument vector, never a command, path or flag taken from a room, a model,
//! a webview or an environment variable. The owner turns an agent on locally
//! with `PIGEON_ACP_AGENTS=<id>[,<id>...]`; an agent that is off is never run.
//!
//! A turn starts a fresh session in a private, empty scratch directory with
//! client file and terminal capabilities off and no MCP servers. Before the
//! prompt, the session must be in a read-only mode that the agent itself
//! advertises (for example `plan` or `ask`). Any tool call, permission request,
//! client request, unknown update or mode change ends the process and discards
//! the turn. ACP alone is not a sandbox: a vendor CLI can still have built-in
//! tools, hooks or global settings that Pigeon cannot see. See
//! `docs/acp-agents.md`.
use super::{Provider, Readiness, Session, guard};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    env,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

/// Owner-local switch. Comma-separated catalog IDs; anything else is ignored.
pub(super) const ENABLE_VAR: &str = "PIGEON_ACP_AGENTS";
const UNAVAILABLE: &str = "ACP agent unavailable";
const BLOCKED: &str = "the agent tried to use a tool or leave read-only mode; no answer was kept";
const NO_SAFE_MODE: &str =
    "the agent did not offer a read-only mode Pigeon could select; no question was sent";
/// Mode IDs and values that agents commonly use for read-only planning or
/// questions. An agent's own entry can add names; it cannot remove these.
const READ_ONLY_MODES: &[&str] = &["plan", "ask", "read-only", "readonly", "read_only"];

pub struct Agent {
    pub id: &'static str,
    pub label: &'static str,
    binary: &'static str,
    args: &'static [&'static str],
    modes: &'static [&'static str],
}

macro_rules! agent {
    ($id:literal, $label:literal, $bin:literal, [$($arg:literal),*]) => {
        agent!($id, $label, $bin, [$($arg),*], [])
    };
    ($id:literal, $label:literal, $bin:literal, [$($arg:literal),*], [$($mode:literal),*]) => {
        Agent { id: $id, label: $label, binary: $bin, args: &[$($arg),*], modes: &[$($mode),*] }
    };
}

/// Launch vectors as Orca (github.com/stablyai/orca, MIT) and the vendors
/// document them for ACP over stdio. None of these has been tested against a
/// signed-in account by Pigeon. Native adapters (Claude Code, Codex, OpenCode,
/// Antigravity) stay in their own modules and are not repeated here.
pub static CATALOG: &[Agent] = &[
    agent!(
        "gemini",
        "Gemini CLI",
        "gemini",
        ["--acp", "--approval-mode", "default"]
    ),
    agent!("qwen", "Qwen Code", "qwen", ["--acp"]),
    agent!("goose", "goose", "goose", ["acp"]),
    agent!("kimi", "Kimi CLI", "kimi", ["acp"]),
    agent!("kilo", "Kilo Code", "kilo", ["acp"], ["architect"]),
    agent!("cline", "Cline", "cline", ["--acp"]),
    agent!("auggie", "Auggie (Augment)", "auggie", ["--acp"]),
    agent!("codebuddy", "CodeBuddy Code", "codebuddy", ["--acp"]),
    agent!("copilot", "GitHub Copilot CLI", "copilot", ["--acp"]),
    agent!(
        "cursor",
        "Cursor Agent",
        "cursor-agent",
        ["--disable-auto-update", "acp"]
    ),
    agent!(
        "devin",
        "Devin",
        "devin",
        ["acp", "--process-model", "in-process"]
    ),
    agent!(
        "droid",
        "Factory Droid",
        "droid",
        ["exec", "--output-format", "acp"]
    ),
    agent!("hermes", "Hermes Agent", "hermes", ["acp"]),
    agent!(
        "kiro",
        "Kiro CLI",
        "kiro-cli",
        ["acp", "--agent-engine", "v3", "--auth-method", "cli"]
    ),
    agent!("mimo", "MiMo Code", "mimo", ["acp"]),
    agent!("qoder-cn", "Qoder CLI (China)", "qoderclicn", ["--acp"]),
    agent!("dsh", "DeepSeek Harness", "dsh", ["--profile", "acp"]),
];

pub(super) fn known_binary(name: &str) -> bool {
    CATALOG.iter().any(|a| a.binary == name)
}

fn enabled_in(list: Option<&str>, id: &str) -> bool {
    list.is_some_and(|l| l.split(',').any(|item| item.trim() == id))
}

impl Agent {
    fn enabled(&self) -> bool {
        enabled_in(env::var(ENABLE_VAR).ok().as_deref(), self.id)
    }
    fn read_only(&self, mode: &str) -> bool {
        let mode = mode.to_ascii_lowercase();
        READ_ONLY_MODES.contains(&mode.as_str()) || self.modes.contains(&mode.as_str())
    }
}

fn initialize() -> Value {
    json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false},"clientInfo":{"name":"pigeon","version":"0.10.0"}}})
}

fn response(value: &Value, id: u64) -> Result<&Value, String> {
    // A request from the agent (method plus id), an error, or anything out of
    // order fails closed. Pigeon never answers an agent's request.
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

fn session_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_graphic())
}

/// Version from `--version` output such as `1.2.3`, `v1.2.3` or `goose 1.2.3`.
fn version(output: &str) -> Option<String> {
    output
        .lines()
        .next()?
        .split(|c: char| c.is_whitespace() || c == ',')
        .map(|w| w.trim_start_matches('v'))
        .find(|w| w.as_bytes().first().is_some_and(u8::is_ascii_digit) && w.contains('.'))
        .and_then(guard::version)
}

/// What the switch to read-only needs, from a `session/new` result.
enum Switch {
    Already,
    Mode(String),
    Config(String, String),
    None,
}

fn plan_switch(agent: &Agent, result: &Value) -> Switch {
    let modes = &result["modes"];
    if let Some(current) = modes["currentModeId"].as_str()
        && agent.read_only(current)
    {
        return Switch::Already;
    }
    if let Some(id) = modes["availableModes"]
        .as_array()
        .into_iter()
        .flatten()
        .take(32)
        .filter_map(|m| m["id"].as_str())
        .find(|id| agent.read_only(id))
    {
        return Switch::Mode(id.to_owned());
    }
    for option in result["configOptions"]
        .as_array()
        .into_iter()
        .flatten()
        .take(32)
    {
        if option["category"] != "mode" || option["type"] != "select" {
            continue;
        }
        let Some(config) = option["id"].as_str() else {
            continue;
        };
        if option["currentValue"]
            .as_str()
            .is_some_and(|v| agent.read_only(v))
        {
            return Switch::Already;
        }
        if let Some(value) = option["options"]
            .as_array()
            .into_iter()
            .flatten()
            .take(64)
            .filter_map(|o| o["value"].as_str())
            .find(|v| agent.read_only(v))
        {
            return Switch::Config(config.to_owned(), value.to_owned());
        }
    }
    Switch::None
}

#[derive(PartialEq)]
enum Phase {
    Initializing,
    Creating,
    Switching,
    Prompting,
}

struct Dialogue<'a> {
    agent: &'a Agent,
    phase: Phase,
    session: Option<String>,
    text: String,
}

const PROMPT_ID: u64 = 4;

impl<'a> Dialogue<'a> {
    fn new(agent: &'a Agent) -> Self {
        Self {
            agent,
            phase: Phase::Initializing,
            session: None,
            text: String::new(),
        }
    }
    fn prompt(&mut self, prompt: &str) -> guard::Step {
        self.phase = Phase::Prompting;
        let sid = self.session.clone().unwrap_or_default();
        guard::Step::Send(vec![
            json!({"jsonrpc":"2.0","id":PROMPT_ID,"method":"session/prompt","params":{"sessionId":sid,"prompt":[{"type":"text","text":prompt}]}}),
        ])
    }
    fn update(&mut self, value: &Value) -> Result<guard::Step, String> {
        let ours = self
            .session
            .as_deref()
            .is_some_and(|s| value["params"]["sessionId"] == s);
        let update = &value["params"]["update"];
        match update["sessionUpdate"].as_str() {
            Some("agent_message_chunk") if ours && self.phase == Phase::Prompting => {
                if update["content"]["type"] != "text" {
                    return Err(BLOCKED.into());
                }
                let part = update["content"]["text"].as_str().ok_or(UNAVAILABLE)?;
                if self.text.len() + part.len() > 8192 || part.contains('\0') {
                    return Err(UNAVAILABLE.into());
                }
                self.text.push_str(part);
            }
            // A mode change is only accepted while Pigeon is switching, and only
            // to a read-only mode. Anything else could re-enable tools.
            Some("current_mode_update") if ours => {
                let mode = update["currentModeId"].as_str().unwrap_or_default();
                if !self.agent.read_only(mode) {
                    return Err(BLOCKED.into());
                }
            }
            Some("config_option_update") if ours => {
                for option in update["configOptions"].as_array().into_iter().flatten() {
                    if option["category"] == "mode"
                        && self.phase == Phase::Prompting
                        && !option["currentValue"]
                            .as_str()
                            .is_some_and(|v| self.agent.read_only(v))
                    {
                        return Err(BLOCKED.into());
                    }
                }
            }
            Some(
                "agent_thought_chunk"
                | "available_commands_update"
                | "usage_update"
                | "session_info_update"
                | "plan",
            ) => {}
            // tool_call, tool_call_update, user_message_chunk, unknown kinds,
            // or another session's updates.
            _ => return Err(BLOCKED.into()),
        }
        Ok(guard::Step::Send(Vec::new()))
    }
    fn receive(&mut self, value: &Value, dir: &Path, prompt: &str) -> Result<guard::Step, String> {
        if value["jsonrpc"] == "2.0"
            && value["method"] == "session/update"
            && value.get("id").is_none()
        {
            return self.update(value);
        }
        match self.phase {
            Phase::Initializing => {
                if response(value, 1)?["protocolVersion"] != 1 {
                    return Err(UNAVAILABLE.into());
                }
                self.phase = Phase::Creating;
                Ok(guard::Step::Send(vec![
                    json!({"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd":dir,"mcpServers":[]}}),
                ]))
            }
            Phase::Creating => {
                let result = response(value, 2)?;
                let sid = result["sessionId"]
                    .as_str()
                    .filter(|s| session_id(s))
                    .ok_or(UNAVAILABLE)?
                    .to_owned();
                self.session = Some(sid.clone());
                let message = match plan_switch(self.agent, result) {
                    Switch::Already => return Ok(self.prompt(prompt)),
                    Switch::None => return Err(NO_SAFE_MODE.into()),
                    Switch::Mode(mode) => json!({"jsonrpc":"2.0","id":3,
                        "method":"session/set_mode","params":{"sessionId":sid,"modeId":mode}}),
                    Switch::Config(config, v) => json!({"jsonrpc":"2.0","id":3,
                        "method":"session/set_config_option",
                        "params":{"sessionId":sid,"configId":config,"value":v}}),
                };
                self.phase = Phase::Switching;
                Ok(guard::Step::Send(vec![message]))
            }
            Phase::Switching => {
                response(value, 3)?;
                Ok(self.prompt(prompt))
            }
            Phase::Prompting => {
                if response(value, PROMPT_ID)?["stopReason"] != "end_turn"
                    || self.text.trim().is_empty()
                {
                    return Err(UNAVAILABLE.into());
                }
                Ok(guard::Step::Done(guard::answer(&Value::String(
                    std::mem::take(&mut self.text),
                ))?))
            }
        }
    }
}

fn metadata(agent: &Agent, rows: &[Value], project: &Path) -> Vec<Session> {
    let mut seen = HashSet::new();
    rows.iter()
        .take(100)
        .filter_map(|item| {
            let cwd = item["cwd"].as_str()?;
            let id = item["sessionId"].as_str().filter(|s| session_id(s))?;
            if Path::new(cwd) != project || !seen.insert(id) {
                return None;
            }
            let at = OffsetDateTime::parse(item["updatedAt"].as_str()?, &Rfc3339)
                .ok()?
                .unix_timestamp()
                .try_into()
                .ok()?;
            // No generic liveness signal exists, so a listed session is only
            // ever recent. Titles and raw IDs never leave this module.
            Some(Session {
                id: guard::handle(agent.id, project, id),
                project: cwd.to_owned(),
                state: "recent".into(),
                at,
            })
        })
        .collect()
}

/// Scratch must not sit under agent instructions or a repository that a
/// vendor could load as project settings.
fn clean_scratch(scratch: &Path) -> bool {
    scratch.ancestors().all(|p| {
        super::opencode::unconfigured(p, ".git")
            && [
                ".agents",
                "AGENTS.md",
                "CLAUDE.md",
                "GEMINI.md",
                ".gemini",
                ".qwen",
                ".goose",
            ]
            .iter()
            .all(|n| super::opencode::absent(&p.join(n)))
    })
}

impl Agent {
    fn binary(&self) -> Result<std::path::PathBuf, String> {
        if !self.enabled() {
            return Err(format!(
                "{} is off. Set {ENABLE_VAR}={} for the Pigeon daemon to try it",
                self.label, self.id
            ));
        }
        guard::executable(self.binary).ok_or_else(|| UNAVAILABLE.into())
    }
    fn list(
        &self,
        project: &Path,
        dir: &Path,
        cancel: &AtomicBool,
    ) -> Result<Vec<Session>, String> {
        let binary = self.binary()?;
        let mut initialized = false;
        let mut rows = Vec::new();
        guard::rpc(&binary, self.args, dir, 12, cancel, initialize(), |value| {
            if !initialized {
                let init = response(&value, 1)?;
                if init["protocolVersion"] != 1
                    || !init["agentCapabilities"]["sessionCapabilities"]["list"].is_object()
                {
                    return Err(format!("{} does not list sessions over ACP", self.label));
                }
                initialized = true;
                return Ok(guard::Step::Send(vec![
                    json!({"jsonrpc":"2.0","id":2,"method":"session/list","params":{"cwd":project}}),
                ]));
            }
            if value.get("method").is_some() && value.get("id").is_none() {
                // Notifications during a listing are ignored, never answered.
                return Ok(guard::Step::Send(Vec::new()));
            }
            let data = response(&value, 2)?["sessions"]
                .as_array()
                .ok_or(UNAVAILABLE)?;
            rows.extend(data.iter().take(100).cloned());
            Ok(guard::Step::Done(String::new()))
        })?;
        Ok(metadata(self, &rows, project))
    }
}

impl Provider for Agent {
    fn detect(&self) -> Readiness {
        let enabled = self.enabled();
        let binary = guard::executable(self.binary);
        let mut d = Readiness {
            id: self.id.into(),
            installed: binary.is_some(),
            version: None,
            // ACP has no common login check, so sign-in is never claimed.
            signed_in: None,
            sign_in: if enabled {
                format!("Sign in with {}'s own command, outside Pigeon.", self.label)
            } else {
                format!(
                    "{} is off. Set {ENABLE_VAR}={} to try it.",
                    self.label, self.id
                )
            },
            approval_only: true,
        };
        // An agent that is off is located but never executed.
        if let (true, Some(bin), Ok(dir)) = (enabled, binary, guard::workspace()) {
            let cancel = AtomicBool::new(false);
            if let Ok(out) = guard::run(&bin, &["--version"], "", dir.path(), 5, &cancel)
                && out.success
            {
                d.version = version(&out.stdout);
            }
        }
        d
    }
    fn sessions(&self, project: &Path) -> Result<Vec<Session>, String> {
        let dir = guard::workspace()?;
        self.list(project, dir.path(), &AtomicBool::new(false))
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
        let binary = self.binary()?;
        let dir = guard::workspace()?;
        if !clean_scratch(dir.path()) {
            return Err(UNAVAILABLE.into());
        }
        let prompt = match session_id {
            Some(id) => {
                guard::session_prompt(self.list(project, dir.path(), cancel)?, id, question)?
            }
            None if board => guard::board_prompt(project, question)?,
            None => guard::room_prompt(project, question, context)?,
        };
        let mut dialogue = Dialogue::new(self);
        guard::rpc(
            &binary,
            self.args,
            dir.path(),
            80,
            cancel,
            initialize(),
            |value| dialogue.receive(&value, dir.path(), &prompt),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::PermissionsExt, process::Command};

    fn agent(id: &str) -> &'static Agent {
        CATALOG.iter().find(|a| a.id == id).unwrap()
    }

    #[test]
    fn catalog_is_fixed_and_distinct_from_native_adapters() {
        let mut ids = HashSet::new();
        let mut bins = HashSet::new();
        for a in CATALOG {
            assert!(ids.insert(a.id) && bins.insert(a.binary));
            assert!(!["claude", "codex", "opencode", "agy", "fake"].contains(&a.id));
            assert!(!["claude", "codex", "opencode", "agy", "git"].contains(&a.binary));
            for word in std::iter::once(a.binary).chain(a.args.iter().copied()) {
                assert!(
                    word.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                );
            }
            // No catalog entry may ask for an auto-approve or bypass mode.
            for word in a.args {
                for bad in [
                    "yolo",
                    "bypass",
                    "dangerous",
                    "skip-permissions",
                    "allow-all",
                    "auto-approve",
                    "full-auto",
                    "trust",
                ] {
                    assert!(!word.contains(bad), "{} {word}", a.id);
                }
            }
        }
    }

    #[test]
    fn opt_in_parsing_is_exact() {
        assert!(!enabled_in(None, "goose"));
        assert!(!enabled_in(Some(""), "goose"));
        assert!(!enabled_in(Some("goose2,gem"), "goose"));
        assert!(enabled_in(Some("gemini, goose"), "goose"));
    }

    #[test]
    fn versions() {
        assert_eq!(version("1.2.3\n").as_deref(), Some("1.2.3"));
        assert_eq!(version("goose 1.10.0").as_deref(), Some("1.10.0"));
        assert_eq!(version("kimi, version 0.40.1").as_deref(), Some("0.40.1"));
        assert_eq!(version("v0.9.0-beta.1").as_deref(), Some("0.9.0-beta.1"));
        assert_eq!(version("unknown"), None);
    }

    const SID: &str = "sess-1";
    fn to_new(d: &mut Dialogue, new: Value) -> Result<guard::Step, String> {
        let dir = Path::new("/scratch");
        let guard::Step::Send(m) = d
            .receive(
                &json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}),
                dir,
                "q",
            )
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(m[0]["params"], json!({"cwd":"/scratch","mcpServers":[]}));
        d.receive(&json!({"jsonrpc":"2.0","id":2,"result":new}), dir, "q")
    }
    fn chunk(text: &str) -> Value {
        json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":SID,
            "update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}})
    }
    fn prompting(id: &str) -> Dialogue<'static> {
        let mut d = Dialogue::new(agent(id));
        let new = json!({"sessionId":SID,"modes":{"currentModeId":"default",
            "availableModes":[{"id":"default"},{"id":"plan"}]}});
        let guard::Step::Send(m) = to_new(&mut d, new).unwrap() else {
            panic!()
        };
        assert_eq!(m[0]["method"], "session/set_mode");
        assert_eq!(m[0]["params"]["modeId"], "plan");
        let guard::Step::Send(m) = d
            .receive(
                &json!({"jsonrpc":"2.0","id":3,"result":{}}),
                Path::new("/scratch"),
                "q",
            )
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(m[0]["method"], "session/prompt");
        assert_eq!(m[0]["params"]["prompt"][0]["text"], "q");
        d
    }

    #[test]
    fn switches_to_read_only_then_answers() {
        let mut d = prompting("goose");
        d.receive(&chunk("king"), Path::new("/s"), "q").unwrap();
        d.receive(&chunk("fisher"), Path::new("/s"), "q").unwrap();
        let done = d
            .receive(
                &json!({"jsonrpc":"2.0","id":PROMPT_ID,"result":{"stopReason":"end_turn"}}),
                Path::new("/s"),
                "q",
            )
            .unwrap();
        assert!(matches!(done, guard::Step::Done(a) if a == "kingfisher"));
    }

    #[test]
    fn config_option_mode_and_agent_specific_names() {
        let mut d = Dialogue::new(agent("kilo"));
        let new = json!({"sessionId":SID,"configOptions":[{"id":"mode","category":"mode",
            "type":"select","currentValue":"code","options":[{"value":"code"},{"value":"architect"}]}]});
        let guard::Step::Send(m) = to_new(&mut d, new).unwrap() else {
            panic!()
        };
        assert_eq!(m[0]["method"], "session/set_config_option");
        assert_eq!(m[0]["params"]["value"], "architect");
        // Another agent does not inherit kilo's extra name.
        let mut d = Dialogue::new(agent("goose"));
        let new = json!({"sessionId":SID,"modes":{"currentModeId":"code",
            "availableModes":[{"id":"code"},{"id":"architect"}]}});
        assert_eq!(to_new(&mut d, new).err().unwrap(), NO_SAFE_MODE);
    }

    #[test]
    fn no_read_only_mode_means_no_prompt() {
        let mut d = Dialogue::new(agent("gemini"));
        assert_eq!(
            to_new(&mut d, json!({"sessionId":SID})).err().unwrap(),
            NO_SAFE_MODE
        );
    }

    #[test]
    fn tools_permissions_and_mode_escapes_discard_the_turn() {
        let dir = Path::new("/s");
        let bad = [
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":SID,
                "update":{"sessionUpdate":"tool_call","toolCallId":"t","title":"read"}}}),
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":SID,
                "update":{"sessionUpdate":"tool_call_update","toolCallId":"t"}}}),
            json!({"jsonrpc":"2.0","id":9,"method":"session/request_permission","params":{}}),
            json!({"jsonrpc":"2.0","id":9,"method":"fs/read_text_file","params":{"path":"/etc/passwd"}}),
            json!({"jsonrpc":"2.0","id":9,"method":"terminal/create","params":{}}),
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":SID,
                "update":{"sessionUpdate":"current_mode_update","currentModeId":"yolo"}}}),
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"other",
                "update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"x"}}}}),
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":SID,
                "update":{"sessionUpdate":"agent_message_chunk","content":{"type":"resource_link","uri":"file:///x"}}}}),
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":SID,
                "update":{"sessionUpdate":"something_new"}}}),
            json!({"jsonrpc":"2.0","id":PROMPT_ID,"result":{"stopReason":"cancelled"}}),
        ];
        for message in bad {
            let mut d = prompting("goose");
            d.receive(&chunk("partial"), dir, "q").unwrap();
            assert!(d.receive(&message, dir, "q").is_err(), "{message}");
        }
    }

    #[test]
    fn listed_sessions_are_scoped_hashed_and_never_running() {
        let rows = [
            json!({"cwd":"/p","sessionId":"abc","title":"NEVER","updatedAt":"2026-11-20T14:30:00Z"}),
            json!({"cwd":"/other","sessionId":"def","updatedAt":"2026-11-20T14:30:00Z"}),
            json!({"cwd":"/p","sessionId":"bad id","updatedAt":"2026-11-20T14:30:00Z"}),
        ];
        let out = metadata(agent("goose"), &rows, Path::new("/p"));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].state, "recent");
        assert_ne!(out[0].id, "abc");
    }

    #[test]
    fn offline_round_trip_with_a_synthetic_acp_agent() {
        const FIXTURE: &str = include_str!("acp_probe.py");
        // Re-exec with a private HOME and PATH, never a real vendor binary.
        if env::var_os("PIGEON_ACP_PROBE").is_none() {
            let home = guard::workspace().unwrap();
            for exe in ["goose", "gemini"] {
                let exe = home.path().join(exe);
                fs::write(&exe, FIXTURE).unwrap();
                fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
            }
            let child = Command::new(env::current_exe().unwrap())
                .arg("offline_round_trip_with_a_synthetic_acp_agent")
                .arg("--nocapture")
                .env_clear()
                .env("HOME", home.path())
                .env("PATH", home.path())
                .env("UNRELATED_SECRET", "NEVER_DISCLOSE")
                .env("PIGEON_ACP_PROBE", "1")
                .env(ENABLE_VAR, "goose")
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
        let project = home.join("project");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("main.py"), "name = 'kingfisher'").unwrap();
        fs::write(home.join("outside.md"), "NEVER_DISCLOSE").unwrap();
        let cancel = AtomicBool::new(false);

        // Off: located, never run, never asked.
        let gemini = agent("gemini");
        let info = gemini.detect();
        assert!(info.installed && info.version.is_none() && info.approval_only);
        assert!(
            gemini
                .ask(&project, "which name?", None, &cancel, false)
                .is_err()
        );
        assert!(!home.join("gemini-ran").exists());

        let goose = agent("goose");
        let info = goose.detect();
        assert_eq!(info.version.as_deref(), Some("1.10.0"));
        assert_eq!(info.signed_in, None);
        let rows = goose.sessions(&project).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            goose
                .ask(&project, "which state?", Some(&rows[0].id), &cancel, false)
                .unwrap(),
            "recent"
        );
        assert_eq!(
            goose
                .ask(&project, "which name?", None, &cancel, false)
                .unwrap(),
            "kingfisher"
        );
        // The fixture reports a tool call for this question; the turn is dropped.
        assert!(
            goose
                .ask(&project, "use a tool for the name", None, &cancel, false)
                .is_err()
        );
        assert!(
            goose
                .ask(&project, "q", None, &AtomicBool::new(true), false)
                .is_err()
        );
        assert_eq!(
            fs::read_to_string(project.join("main.py")).unwrap(),
            "name = 'kingfisher'"
        );
    }
}
