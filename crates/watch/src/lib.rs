//! Solo agent watch layer: an owner-local view of the coding agents running on
//! this machine. Agents report through opt-in hooks (see `hook`). Only state,
//! tool names and file names are kept; prompts, commands, tool inputs and
//! answers never enter the registry. The one exception is an open permission
//! prompt from a control-mode hook: its request is held in memory, for the
//! owner to answer, until it is answered. Nothing here is sent to a room.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};

pub mod hook;
pub mod peek;
pub mod terminal;
#[cfg(test)]
mod tests;

/// Agents kept in the registry; the least recently heard are dropped first.
pub const MAX_AGENTS: usize = 200;
/// Steps kept per agent for its timeline.
pub const MAX_STEPS: usize = 40;
pub const MAX_LABELS: usize = 500;
pub const MAX_NAME: usize = 40;
pub const MAX_TASK: usize = 120;
/// Tags per label, and characters per tag.
pub const MAX_TAGS: usize = 6;
pub const MAX_TAG: usize = 24;
const MAX_WHY: usize = 160;
const MAX_DETAIL: usize = 80;
const MAX_FOLDER: usize = 1024;
/// A working agent with no report for this long is shown as quiet.
pub const QUIET_SECS: u64 = 600;
/// The same tool call this many times in a row is shown as a possible loop.
pub const LOOP_REPEATS: u32 = 5;
const LIVE_SECS: u64 = 120;
/// Messages waiting for one agent, and characters per message.
pub const MAX_NOTES: usize = 5;
pub const MAX_NOTE: usize = 2000;
/// Hook events whose output Claude Code reads, by name.
pub const CONTROL_HOOKS: [&str; 8] = [
    "PermissionRequest",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "UserPromptSubmit",
    "Stop",
    "SessionStart",
    "SessionEnd",
];
const RECENT_SECS: u64 = 3600;
/// Characters shown of a permission request. A longer one can be denied but
/// not allowed from Pigeon: nobody should approve what they can't read.
pub const MAX_ASK: usize = 4000;
const MAX_ASKS: usize = 50;
/// A waiting hook asks every second; without a word for this long it is gone.
const ASK_GONE_SECS: u64 = 10;

pub const SPRITES: [&str; 8] = [
    "pigeon", "owl", "crow", "parrot", "robot", "ghost", "slime", "cat",
];
pub const COLORS: [&str; 8] = [
    "coral", "amber", "lime", "teal", "sky", "violet", "rose", "slate",
];
const ADJECTIVES: [&str; 16] = [
    "Amber", "Brisk", "Calm", "Dusky", "Eager", "Fleet", "Gentle", "Hazel", "Ivory", "Jade",
    "Keen", "Lucky", "Misty", "Noble", "Quiet", "Rusty",
];
const BIRDS: [&str; 16] = [
    "Heron", "Kestrel", "Finch", "Wren", "Plover", "Swift", "Robin", "Tern", "Lark", "Egret",
    "Ibis", "Kite", "Merlin", "Osprey", "Pipit", "Starling",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Working,
    Waiting,
    Idle,
    Done,
    Failed,
}

/// What a hook reported, already reduced to what the watch keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Start,
    Prompt,
    Tool,
    ToolDone,
    ToolFailed,
    Waiting,
    Idle,
    Done,
    Failed,
    End,
    SubStart,
    SubStop,
}

impl Event {
    pub const ALL: [(&'static str, Event); 12] = [
        ("start", Event::Start),
        ("prompt", Event::Prompt),
        ("tool", Event::Tool),
        ("tool_done", Event::ToolDone),
        ("tool_failed", Event::ToolFailed),
        ("waiting", Event::Waiting),
        ("idle", Event::Idle),
        ("done", Event::Done),
        ("failed", Event::Failed),
        ("end", Event::End),
        ("sub_start", Event::SubStart),
        ("sub_stop", Event::SubStop),
    ];
    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(_, e)| *e == self)
            .map(|p| p.0)
            .unwrap_or("tool")
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.iter().find(|(n, _)| *n == s).map(|p| p.1)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub provider: String,
    pub session: String,
    /// A subagent inside `session`, when the provider names one.
    pub agent: Option<String>,
    /// The subagent type, such as `Explore`.
    pub sub: Option<String>,
    pub event: Option<Event>,
    pub tool: Option<String>,
    pub detail: Option<String>,
    /// A short hash of the tool call, used only to notice repeats.
    pub fingerprint: Option<String>,
    pub why: Option<String>,
    pub folder: Option<String>,
    pub branch: Option<String>,
    pub title: Option<String>,
    /// Generic reporters may name a parent session of the same provider.
    pub parent: Option<String>,
    /// The hook runs in control mode (`pigeon watch hook claude --control`)
    /// and reads the reply: pause, stop and messages can reach the agent.
    pub control: bool,
    /// Control mode only: the provider's hook event name, from `CONTROL_HOOKS`.
    pub hook: Option<String>,
    /// Control mode only: the session transcript, read on demand for Peek.
    pub transcript: Option<String>,
    /// Control mode only: what an open permission prompt asks to run.
    pub ask: Option<String>,
    /// `ask` was cut to `MAX_ASK`.
    pub ask_cut: bool,
    /// The panes and app the agent runs in, to jump to it.
    pub terminal: Option<terminal::Terminal>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Step {
    pub at: u64,
    pub event: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Agent {
    pub key: String,
    pub provider: String,
    pub session: String,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub sub: Option<String>,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    pub state: State,
    #[serde(default)]
    pub why: Option<String>,
    #[serde(default)]
    pub tool: Option<String>,
    #[serde(default)]
    pub detail: Option<String>,
    pub first_at: u64,
    pub last_at: u64,
    pub state_at: u64,
    #[serde(default)]
    pub tools: u32,
    #[serde(default)]
    pub failures: u32,
    #[serde(default)]
    pub repeat: u32,
    #[serde(default)]
    pub print: Option<String>,
    #[serde(default)]
    pub steps: VecDeque<Step>,
    /// Its hook runs in control mode, so pause, stop and messages can reach it.
    #[serde(default)]
    pub control: bool,
    /// Control mode only: where its transcript is, for Peek. Never read
    /// except when the owner asks.
    #[serde(default)]
    pub transcript: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<terminal::Terminal>,
}

/// An open permission prompt whose hook waits for the owner's answer. Never
/// written to disk.
#[derive(Clone, Debug)]
pub struct Ask {
    pub id: u64,
    /// The agent that asks: a session or one of its helpers.
    pub key: String,
    tool: Option<String>,
    text: String,
    cut: bool,
    /// The tool call's hash, so an answer reaches only the call it was for.
    print: Option<String>,
    at: u64,
    /// When its hook last asked for the answer.
    seen: u64,
    answer: Option<bool>,
}

impl Ask {
    fn open(&self, now: u64) -> bool {
        self.answer.is_none() && now.saturating_sub(self.seen) < ASK_GONE_SECS
    }
}

/// A message from the owner, waiting for the agent's next hook.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Note {
    pub id: u64,
    pub at: u64,
    pub text: String,
}

/// What the owner asked of one session, until its hook picks it up.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Control {
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub stop: bool,
    #[serde(default)]
    pub notes: VecDeque<Note>,
    #[serde(default)]
    pub next: u64,
}

/// What a control-mode hook should tell its agent.
#[derive(Clone, Debug, PartialEq)]
pub enum Directive {
    /// Nothing: the agent carries on as usual.
    None,
    /// Paused: hold before the tool runs, and poll until resumed.
    Hold,
    /// A permission prompt is open: poll for the owner's answer to this id.
    Ask(u64),
    /// End the turn now.
    Stop,
    /// Add the owner's messages to the agent's context.
    Context(String),
    /// The turn was ending: keep going with the owner's messages.
    Continue(String),
}

impl Directive {
    pub fn to_value(&self) -> Value {
        match self {
            Directive::None => json!({"directive":"none"}),
            Directive::Hold => json!({"directive":"hold"}),
            Directive::Ask(id) => json!({"directive":"ask","id":id}),
            Directive::Stop => json!({"directive":"stop"}),
            Directive::Context(t) => json!({"directive":"context","text":t}),
            Directive::Continue(t) => json!({"directive":"continue","text":t}),
        }
    }
}

/// Keep line breaks, drop other control and direction-override characters,
/// trim and cap. For the owner's own messages to an agent.
pub fn clean_note(s: &str, max: usize) -> Option<String> {
    let text: String = s
        .chars()
        .filter(|c| {
            *c == '\n'
                || !(c.is_control()
                    || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        })
        .collect();
    let text = text.trim();
    (!text.is_empty() && text.chars().count() <= max).then(|| text.to_owned())
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Label {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sprite: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    /// Pinned agents and folders sort first in the list.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

impl Label {
    fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.sprite.is_none()
            && self.color.is_none()
            && self.task.is_none()
            && !self.pinned
            && self.tags.is_empty()
    }
}

/// Clean, de-duplicate (ignoring case) and bound a list of tags.
fn tags_of(v: &Value) -> Result<Vec<String>, String> {
    let list = v.as_array().ok_or("invalid_tags")?;
    if list.len() > MAX_TAGS {
        return Err("invalid_tags".into());
    }
    let mut out: Vec<String> = Vec::new();
    for t in list {
        let t = t.as_str().ok_or("invalid_tags")?;
        if t.chars().count() > MAX_TAG {
            return Err("invalid_tags".into());
        }
        let Some(t) = clean(t.trim_start_matches('#'), MAX_TAG) else {
            continue;
        };
        if !out.iter().any(|o| o.eq_ignore_ascii_case(&t)) {
            out.push(t);
        }
    }
    Ok(out)
}

/// Labels are kept per agent (`agent:KEY`) or per folder (`folder:PATH`); a
/// folder label names every agent that starts there.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Watch {
    #[serde(default)]
    pub agents: Vec<Agent>,
    #[serde(default)]
    pub labels: BTreeMap<String, Label>,
    /// Pause, stop and messages per session (root agent key).
    #[serde(default)]
    pub controls: BTreeMap<String, Control>,
    #[serde(skip)]
    pub asks: Vec<Ask>,
    /// Kept across restarts so an old answer never fits a new prompt.
    #[serde(default)]
    pub next_ask: u64,
}

/// Remove control and direction-override characters, collapse whitespace and
/// cap the length in characters.
pub fn clean(s: &str, max: usize) -> Option<String> {
    let text: String = s
        .chars()
        .map(|c| {
            if c.is_control()
                || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let text: String = text.chars().take(max).collect();
    (!text.is_empty()).then_some(text)
}

/// Text the owner is asked to approve: line breaks and tabs stay, every other
/// invisible or direction-changing character is spelled out, never dropped.
/// Returns whether it was cut to `max` characters.
pub fn visible(s: &str, max: usize) -> (String, bool) {
    let mut out = String::new();
    let mut n = 0;
    for c in s.chars() {
        let hidden = (c.is_control() && !matches!(c, '\n' | '\t'))
            || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
                | '\u{e0000}'..='\u{e007f}');
        let piece = if hidden {
            c.escape_unicode().to_string()
        } else {
            c.to_string()
        };
        n += piece.chars().count();
        if n > max {
            return (out, true);
        }
        out.push_str(&piece);
    }
    (out, false)
}

/// Session, agent and provider ids: short, printable, no path separators
/// other than the ones a provider id may contain.
pub fn valid_id(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

fn hash(s: &str) -> u64 {
    // FNV-1a: stable across builds, so default names never change.
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

pub fn default_name(key: &str) -> String {
    let h = hash(key);
    format!(
        "{} {}",
        ADJECTIVES[(h % 16) as usize],
        BIRDS[((h >> 8) % 16) as usize]
    )
}
pub fn default_sprite(key: &str) -> &'static str {
    SPRITES[((hash(key) >> 16) % SPRITES.len() as u64) as usize]
}
pub fn default_color(key: &str) -> &'static str {
    COLORS[((hash(key) >> 24) % COLORS.len() as u64) as usize]
}

/// The last two parts of a folder, for compact display.
pub fn place(folder: &str) -> String {
    let parts: Vec<&str> = folder
        .split(['/', '\\'])
        .filter(|p| !p.is_empty())
        .collect();
    match parts.len() {
        0 => folder.to_owned(),
        1 => parts[0].to_owned(),
        n => format!("{}/{}", parts[n - 2], parts[n - 1]),
    }
}

impl Report {
    /// Validate a report received over the owner socket.
    pub fn from_request(req: &Value) -> Result<Self, String> {
        let text = |key: &str, max: usize| -> Result<Option<String>, String> {
            match req.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(s)) => Ok(clean(s, max)),
                _ => Err("invalid".into()),
            }
        };
        let id = |key: &str| -> Result<Option<String>, String> {
            match req.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(s)) if valid_id(s, 128) => Ok(Some(s.clone())),
                _ => Err("invalid_id".into()),
            }
        };
        let provider = id("provider")?
            .filter(|p| p.len() <= 24)
            .ok_or("invalid_id")?;
        let session = id("session")?.ok_or("invalid_id")?;
        let event = match req.get("event").and_then(Value::as_str) {
            Some(e) => Some(Event::parse(e).ok_or("invalid_event")?),
            None => None,
        };
        let folder = match req.get("folder") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if s.len() <= MAX_FOLDER && !s.chars().any(char::is_control) => {
                Some(s.clone()).filter(|s| !s.is_empty())
            }
            _ => return Err("invalid_folder".into()),
        };
        Ok(Report {
            provider,
            session,
            agent: id("agent")?,
            sub: text("sub", MAX_NAME)?,
            event,
            tool: text("tool", MAX_NAME)?,
            detail: text("detail", MAX_DETAIL)?,
            fingerprint: id("fingerprint")?,
            why: text("why", MAX_WHY)?,
            folder,
            branch: text("branch", MAX_DETAIL)?,
            title: text("title", MAX_TASK)?,
            parent: id("parent")?,
            control: match req.get("control") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                _ => return Err("invalid".into()),
            },
            hook: match req.get("hook") {
                None | Some(Value::Null) => None,
                Some(Value::String(h)) if CONTROL_HOOKS.contains(&h.as_str()) => Some(h.clone()),
                Some(Value::String(_)) => None,
                _ => return Err("invalid".into()),
            },
            transcript: match req.get("transcript") {
                None | Some(Value::Null) => None,
                Some(Value::String(t))
                    if t.len() <= MAX_FOLDER && !t.chars().any(char::is_control) =>
                {
                    Some(t.clone())
                }
                _ => return Err("invalid".into()),
            },
            ask: match req.get("ask") {
                None | Some(Value::Null) => None,
                // The hook already spelled out what can't be seen.
                Some(Value::String(t)) if visible(t, MAX_ASK) == (t.clone(), false) => {
                    Some(t.clone())
                }
                _ => return Err("invalid".into()),
            },
            ask_cut: match req.get("ask_cut") {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                _ => return Err("invalid".into()),
            },
            terminal: match req.get("terminal") {
                None | Some(Value::Null) => None,
                Some(t) => Some(terminal::Terminal::from_value(t)?),
            },
        })
    }

    pub fn to_request(&self) -> Value {
        let mut map = serde_json::Map::new();
        map.insert("op".into(), json!("watch_event"));
        map.insert("provider".into(), json!(self.provider));
        map.insert("session".into(), json!(self.session));
        let mut put = |k: &str, v: &Option<String>| {
            if let Some(v) = v {
                map.insert(k.into(), json!(v));
            }
        };
        put("agent", &self.agent);
        put("sub", &self.sub);
        put("tool", &self.tool);
        put("detail", &self.detail);
        put("fingerprint", &self.fingerprint);
        put("why", &self.why);
        put("folder", &self.folder);
        put("branch", &self.branch);
        put("title", &self.title);
        put("parent", &self.parent);
        put("hook", &self.hook);
        put("transcript", &self.transcript);
        put("ask", &self.ask);
        if self.ask_cut {
            map.insert("ask_cut".into(), json!(true));
        }
        if let Some(t) = &self.terminal {
            map.insert("terminal".into(), t.to_value());
        }
        if self.control {
            map.insert("control".into(), json!(true));
        }
        if let Some(e) = self.event {
            map.insert("event".into(), json!(e.name()));
        }
        Value::Object(map)
    }
}

fn root_key(provider: &str, session: &str) -> String {
    format!("{provider}:{session}")
}

impl Watch {
    fn find(&mut self, key: &str) -> Option<&mut Agent> {
        self.agents.iter_mut().find(|a| a.key == key)
    }

    fn ensure(&mut self, key: &str, r: &Report, parent: Option<String>, now: u64) -> &mut Agent {
        if self.agents.iter().all(|a| a.key != key) {
            if self.agents.len() >= MAX_AGENTS {
                // Drop the agent heard from least recently.
                if let Some(i) = self
                    .agents
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, a)| (a.state != State::Done, a.last_at))
                    .map(|(i, _)| i)
                {
                    self.agents.remove(i);
                }
            }
            self.agents.push(Agent {
                key: key.to_owned(),
                provider: r.provider.clone(),
                session: r.session.clone(),
                parent,
                sub: None,
                folder: r.folder.clone().unwrap_or_default(),
                branch: None,
                title: None,
                state: State::Idle,
                why: None,
                tool: None,
                detail: None,
                first_at: now,
                last_at: now,
                state_at: now,
                tools: 0,
                failures: 0,
                repeat: 0,
                print: None,
                steps: VecDeque::new(),
                control: false,
                transcript: None,
                terminal: None,
            });
        }
        self.find(key).expect("agent just ensured")
    }

    /// Apply one report. Unknown or missing events only refresh `last_at`.
    pub fn ingest(&mut self, r: &Report, now: u64) {
        let root = root_key(&r.provider, &r.session);
        let parent_root = r.parent.as_deref().map(|p| root_key(&r.provider, p));
        let (key, parent) = match &r.agent {
            Some(agent) => (format!("{root}/{agent}"), Some(root.clone())),
            None => (root.clone(), parent_root.filter(|p| *p != root)),
        };
        if r.event == Some(Event::SubStop) && self.agents.iter().all(|a| a.key != key) {
            return;
        }
        if let Some(p) = &parent {
            // A subagent may report before its parent has.
            let parent_report = Report {
                agent: None,
                session: p.split_once(':').map(|x| x.1).unwrap_or(&r.session).into(),
                ..r.clone()
            };
            let p_agent = self.ensure(p, &parent_report, None, now);
            p_agent.last_at = p_agent.last_at.max(now);
            if r.event == Some(Event::SubStart) && p_agent.state != State::Waiting {
                set_state(p_agent, State::Working, now);
            }
        }
        if r.control {
            let root_agent = self.ensure(&root, r, None, now);
            root_agent.control = true;
            if r.transcript.is_some() {
                root_agent.transcript = r.transcript.clone();
            }
        }
        if r.terminal.is_some() {
            self.ensure(&root, r, None, now).terminal = r.terminal.clone();
        }
        self.settle(&key, &root, r, now);
        let asking = self.asks.iter().any(|x| x.key == key && x.open(now));
        let a = self.ensure(&key, r, parent, now);
        a.last_at = now;
        if a.folder.is_empty()
            && let Some(f) = &r.folder
        {
            a.folder = f.clone();
        }
        if r.sub.is_some() {
            a.sub = r.sub.clone();
        }
        if r.branch.is_some() {
            a.branch = r.branch.clone();
        }
        if r.title.is_some() {
            a.title = r.title.clone();
        }
        let Some(event) = r.event else { return };
        match event {
            Event::Start => {
                if a.state == State::Done || a.state == State::Failed {
                    set_state(a, State::Idle, now);
                }
            }
            Event::Prompt | Event::SubStart => {
                set_state(a, State::Working, now);
                a.why = None;
            }
            Event::Tool => {
                set_state(a, State::Working, now);
                a.why = None;
                a.tools = a.tools.saturating_add(1);
                a.tool = r.tool.clone();
                a.detail = r.detail.clone();
                if r.fingerprint.is_some() && r.fingerprint == a.print {
                    a.repeat = a.repeat.saturating_add(1);
                } else {
                    a.repeat = 1;
                    a.print = r.fingerprint.clone();
                }
            }
            Event::ToolDone if asking => {}
            Event::ToolDone => {
                if a.state == State::Waiting {
                    a.why = None;
                }
                set_state(a, State::Working, now);
            }
            Event::ToolFailed => {
                a.failures = a.failures.saturating_add(1);
                if !asking {
                    set_state(a, State::Working, now);
                }
            }
            Event::Waiting => {
                set_state(a, State::Waiting, now);
                a.why = r
                    .why
                    .clone()
                    .or_else(|| r.tool.as_ref().map(|t| format!("Permission to use {t}")));
            }
            Event::Idle => {
                set_state(a, State::Idle, now);
                a.why = r.why.clone();
            }
            Event::Done | Event::End | Event::SubStop => set_state(a, State::Done, now),
            Event::Failed => {
                set_state(a, State::Failed, now);
                a.why = r.why.clone();
            }
        }
        // Tool completions would double the timeline without adding news.
        if !matches!(event, Event::ToolDone) {
            a.steps.push_back(Step {
                at: now,
                event: event.name().into(),
                tool: r.tool.clone(),
                detail: r.detail.clone(),
            });
            while a.steps.len() > MAX_STEPS {
                a.steps.pop_front();
            }
        }
        if matches!(event, Event::End) && r.agent.is_none() {
            // Nothing waits for a session that has ended.
            self.controls.remove(&root);
        }
        if matches!(event, Event::End) {
            // The session ended, so its subagents did too.
            let parent_key = key.clone();
            for child in self
                .agents
                .iter_mut()
                .filter(|c| c.parent.as_deref() == Some(&parent_key))
            {
                if matches!(child.state, State::Working | State::Waiting | State::Idle) {
                    set_state(child, State::Done, now);
                }
            }
        }
    }

    /// Open a new permission prompt, and close the ones this report shows are
    /// over: the call ran or failed, a later call started, or the turn ended.
    /// Claude Code doesn't tell a waiting hook that its prompt was answered
    /// in the terminal.
    fn settle(&mut self, key: &str, root: &str, r: &Report, now: u64) {
        match r.event {
            Some(Event::ToolDone | Event::ToolFailed) if r.fingerprint.is_some() => self
                .asks
                .retain(|x| x.key != key || x.print != r.fingerprint),
            // Calls made together start within a moment of each other.
            Some(Event::Tool) => self
                .asks
                .retain(|x| x.key != key || now.saturating_sub(x.at) <= 3),
            Some(Event::End) => self.asks.retain(|x| Self::root_of(&x.key) != root),
            Some(Event::Prompt | Event::Idle | Event::Done | Event::Failed | Event::SubStop) => {
                self.asks.retain(|x| x.key != key)
            }
            _ => {}
        }
        let Some(text) = r.ask.as_ref().filter(|_| r.control) else {
            return;
        };
        self.asks
            .retain(|x| now.saturating_sub(x.seen) < ASK_GONE_SECS);
        if self.asks.len() >= MAX_ASKS {
            // Its hook goes quiet, and the terminal prompt still stands.
            self.asks.remove(0);
        }
        self.next_ask += 1;
        self.asks.push(Ask {
            id: self.next_ask,
            key: key.to_owned(),
            tool: r.tool.clone(),
            text: text.clone(),
            cut: r.ask_cut,
            print: r.fingerprint.clone(),
            at: now,
            seen: now,
            answer: None,
        });
    }

    /// Set or clear the label for `agent:KEY` or `folder:PATH`. Empty fields
    /// clear; missing fields keep their value.
    pub fn label(&mut self, target: &str, req: &Value) -> Result<(), String> {
        let target_ok = match target.split_once(':') {
            Some(("agent", key)) => self.agents.iter().any(|a| a.key == key),
            Some(("folder", path)) => {
                !path.is_empty()
                    && path.len() <= MAX_FOLDER
                    && self.agents.iter().any(|a| a.folder == path)
            }
            _ => false,
        };
        if !target_ok {
            return Err("unknown_agent".into());
        }
        let mut label = self.labels.get(target).cloned().unwrap_or_default();
        let field =
            |key: &str, max: usize, list: &[&str]| -> Result<Option<Option<String>>, String> {
                match req.get(key) {
                    None | Some(Value::Null) => Ok(None),
                    Some(Value::String(s)) if s.trim().is_empty() => Ok(Some(None)),
                    Some(Value::String(s)) if !list.is_empty() => list
                        .contains(&s.as_str())
                        .then(|| Some(Some(s.clone())))
                        .ok_or_else(|| format!("invalid_{key}")),
                    Some(Value::String(s)) if s.chars().count() <= max => Ok(Some(clean(s, max))),
                    _ => Err(format!("invalid_{key}")),
                }
            };
        if let Some(v) = field("name", MAX_NAME, &[])? {
            label.name = v;
        }
        if let Some(v) = field("task", MAX_TASK, &[])? {
            label.task = v;
        }
        if let Some(v) = field("sprite", 0, &SPRITES)? {
            label.sprite = v;
        }
        if let Some(v) = field("color", 0, &COLORS)? {
            label.color = v;
        }
        match req.get("pinned") {
            None | Some(Value::Null) => {}
            Some(Value::Bool(b)) => label.pinned = *b,
            Some(_) => return Err("invalid_pinned".into()),
        }
        match req.get("tags") {
            None | Some(Value::Null) => {}
            Some(v) => label.tags = tags_of(v)?,
        }
        if label.is_empty() {
            self.labels.remove(target);
        } else {
            if !self.labels.contains_key(target) && self.labels.len() >= MAX_LABELS {
                return Err("too_many_labels".into());
            }
            self.labels.insert(target.to_owned(), label);
        }
        Ok(())
    }

    /// Forget one agent (and its subagents), or every finished agent with
    /// `key == "finished"`. Labels for folders are kept.
    pub fn forget(&mut self, key: &str) -> Result<usize, String> {
        let before = self.agents.len();
        if key == "finished" {
            self.agents
                .retain(|a| !matches!(a.state, State::Done | State::Failed));
        } else {
            if self.agents.iter().all(|a| a.key != key) {
                return Err("unknown_agent".into());
            }
            self.agents
                .retain(|a| a.key != key && a.parent.as_deref() != Some(key));
        }
        let live: Vec<String> = self.agents.iter().map(|a| a.key.clone()).collect();
        self.controls.retain(|k, _| live.iter().any(|l| l == k));
        self.asks.retain(|x| live.contains(&x.key));
        self.labels.retain(|k, _| match k.split_once(':') {
            Some(("agent", key)) => live.iter().any(|l| l == key),
            _ => true,
        });
        Ok(before - self.agents.len())
    }

    /// The session an agent key belongs to: subagents share their session.
    fn root_of(key: &str) -> &str {
        key.split_once('/').map(|x| x.0).unwrap_or(key)
    }

    /// An owner command for one session: `pause`, `resume`, `stop`,
    /// `message` (with `text`), `cancel` (with the message `id`), or `allow`
    /// and `deny` (with the prompt `id`). Only for agents whose hook runs in
    /// control mode.
    pub fn command(&mut self, key: &str, req: &Value, now: u64) -> Result<(), String> {
        let root = Self::root_of(key).to_owned();
        let agent = self
            .agents
            .iter()
            .find(|a| a.key == root)
            .ok_or("unknown_agent")?;
        if !agent.control {
            return Err("no_control".into());
        }
        if matches!(agent.state, State::Done) && req["action"] != "cancel" {
            return Err("agent_finished".into());
        }
        if let Some(verb @ ("allow" | "deny")) = req["action"].as_str() {
            return self.answer(&root, verb == "allow", req, now);
        }
        let c = self.controls.entry(root.clone()).or_default();
        match req["action"].as_str().ok_or("invalid_action")? {
            "pause" => c.paused = true,
            "resume" => c.paused = false,
            "stop" => {
                c.stop = true;
                c.paused = false;
            }
            "message" => {
                let text = req["text"]
                    .as_str()
                    .and_then(|t| clean_note(t, MAX_NOTE))
                    .ok_or("invalid_text")?;
                if c.notes.len() >= MAX_NOTES {
                    return Err("too_many_messages".into());
                }
                c.next += 1;
                let id = c.next;
                c.notes.push_back(Note { id, at: now, text });
            }
            "cancel" => {
                let id = req["id"].as_u64().ok_or("invalid_id")?;
                let before = c.notes.len();
                c.notes.retain(|n| n.id != id);
                if c.notes.len() == before {
                    return Err("already_delivered".into());
                }
            }
            _ => return Err("invalid_action".into()),
        }
        Ok(())
    }

    fn answer(&mut self, root: &str, allow: bool, req: &Value, now: u64) -> Result<(), String> {
        let id = req["id"].as_u64().ok_or("invalid_id")?;
        let ask = self
            .asks
            .iter_mut()
            .find(|x| x.id == id && Self::root_of(&x.key) == root && x.open(now))
            .ok_or("already_answered")?;
        if allow && ask.cut {
            return Err("ask_too_long".into());
        }
        ask.answer = Some(allow);
        let key = ask.key.clone();
        if !self.asks.iter().any(|x| x.key == key && x.open(now))
            && let Some(a) = self.find(&key)
        {
            set_state(a, State::Working, now);
            a.why = None;
        }
        Ok(())
    }

    /// For a hook that waits on a permission prompt: `hold`, `allow`, `deny`,
    /// `stop`, or `go` when the prompt is over and it should say nothing.
    pub fn poll_ask(
        &mut self,
        provider: &str,
        session: &str,
        id: u64,
        print: Option<&str>,
        now: u64,
    ) -> &'static str {
        let root = root_key(provider, session);
        let Some(i) = self.asks.iter().position(|x| {
            x.id == id && Self::root_of(&x.key) == root && x.print.as_deref() == print
        }) else {
            return "go";
        };
        if let Some(c) = self.controls.get_mut(&root).filter(|c| c.stop) {
            c.stop = false;
            let key = self.asks.remove(i).key;
            if let Some(a) = self.find(&key) {
                // No hook reports the end of an interrupted turn.
                set_state(a, State::Idle, now);
                a.why = None;
            }
            return "stop";
        }
        match self.asks[i].answer {
            None => {
                self.asks[i].seen = now;
                "hold"
            }
            Some(allow) => {
                self.asks.remove(i);
                if allow { "allow" } else { "deny" }
            }
        }
    }

    /// What a control-mode hook should tell its agent after this report.
    /// Stop wins; a pause holds tools; messages go to the main thread only,
    /// as context after a tool or prompt, or as a reason to keep going when
    /// the turn ends. Delivered messages leave the queue.
    pub fn directive(&mut self, r: &Report) -> Directive {
        if !r.control {
            return Directive::None;
        }
        let root = root_key(&r.provider, &r.session);
        let hook = r.hook.as_deref().unwrap_or("");
        if hook == "PermissionRequest" {
            // `ingest` opened it last.
            return match self.asks.last() {
                Some(x) if r.ask.is_some() && x.print == r.fingerprint => Directive::Ask(x.id),
                _ => Directive::None,
            };
        }
        let Some(c) = self.controls.get_mut(&root) else {
            return Directive::None;
        };
        if c.stop && !matches!(hook, "SessionStart" | "SessionEnd" | "") {
            c.stop = false;
            return Directive::Stop;
        }
        if hook == "PreToolUse" && c.paused {
            return Directive::Hold;
        }
        if c.notes.is_empty() || r.agent.is_some() {
            return Directive::None;
        }
        let take = |c: &mut Control| {
            let text = c
                .notes
                .drain(..)
                .map(|n| n.text)
                .collect::<Vec<_>>()
                .join("\n\n");
            format!("Message from the user, sent from Pigeon:\n{text}")
        };
        match hook {
            "PostToolUse" | "UserPromptSubmit" => Directive::Context(take(c)),
            "Stop" => Directive::Continue(take(c)),
            _ => Directive::None,
        }
    }

    /// For a hook that is holding a paused tool: `hold`, `stop` or `go`.
    pub fn poll(&mut self, provider: &str, session: &str) -> &'static str {
        let root = root_key(provider, session);
        match self.controls.get_mut(&root) {
            Some(c) if c.stop => {
                c.stop = false;
                "stop"
            }
            Some(c) if c.paused => "hold",
            _ => "go",
        }
    }

    fn resolve(&self, a: &Agent) -> Value {
        let own = self.labels.get(&format!("agent:{}", a.key));
        let parent = a
            .parent
            .as_ref()
            .and_then(|p| self.agents.iter().find(|x| &x.key == p));
        let folder = self.labels.get(&format!("folder:{}", a.folder));
        let name = own.and_then(|l| l.name.clone()).unwrap_or_else(|| {
            if let Some(p) = parent {
                let base = self.name_of(p);
                return format!("{base} · {}", a.sub.as_deref().unwrap_or("helper"));
            }
            match folder.and_then(|l| l.name.as_ref()) {
                Some(base) => {
                    // Number agents that share a folder name by arrival.
                    let mut peers: Vec<&Agent> = self
                        .agents
                        .iter()
                        .filter(|x| x.parent.is_none() && x.folder == a.folder)
                        .collect();
                    peers.sort_by_key(|x| (x.first_at, x.key.clone()));
                    let n = peers.iter().position(|x| x.key == a.key).unwrap_or(0) + 1;
                    if n == 1 {
                        base.clone()
                    } else {
                        format!("{base} {n}")
                    }
                }
                None => default_name(&a.key),
            }
        });
        let inherit = |pick: fn(&Label) -> Option<String>| {
            own.and_then(pick)
                .or_else(|| {
                    parent.and_then(|p| self.labels.get(&format!("agent:{}", p.key)).and_then(pick))
                })
                .or_else(|| folder.and_then(pick))
        };
        let root_key = parent.map(|p| p.key.as_str()).unwrap_or(&a.key);
        let sprite =
            inherit(|l| l.sprite.clone()).unwrap_or_else(|| default_sprite(root_key).into());
        let color = inherit(|l| l.color.clone()).unwrap_or_else(|| default_color(root_key).into());
        let task = own
            .and_then(|l| l.task.clone())
            .or_else(|| a.title.clone())
            .or_else(|| folder.and_then(|l| l.task.clone()));
        // Subagents follow their parent's pin; tags add up from the folder,
        // the parent and the agent itself.
        let parent_label = parent.and_then(|p| self.labels.get(&format!("agent:{}", p.key)));
        let pinned = [own, parent_label, folder]
            .iter()
            .flatten()
            .any(|l| l.pinned);
        let mut tags: Vec<String> = Vec::new();
        for l in [folder, parent_label, own].into_iter().flatten() {
            for t in &l.tags {
                if !tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                    tags.push(t.clone());
                }
            }
        }
        json!({"name": name, "sprite": sprite, "color": color, "task": task,
            "named": own.and_then(|l| l.name.as_ref()).is_some(),
            "pinned": pinned, "own_pinned": own.is_some_and(|l| l.pinned),
            "tags": tags, "own_tags": own.map(|l| l.tags.clone()).unwrap_or_default()})
    }

    fn name_of(&self, a: &Agent) -> String {
        self.labels
            .get(&format!("agent:{}", a.key))
            .and_then(|l| l.name.clone())
            .unwrap_or_else(|| default_name(&a.key))
    }

    /// The owner view: agents sorted by what needs attention, folders, the
    /// merged recent timeline and counts.
    pub fn view(&self, now: u64) -> Value {
        let mut agents: Vec<(u8, u64, Value)> = self
            .agents
            .iter()
            .map(|a| {
                let quiet = a.state == State::Working && now.saturating_sub(a.last_at) >= QUIET_SECS;
                let looping = a.state == State::Working && a.repeat >= LOOP_REPEATS;
                let age = now.saturating_sub(a.last_at);
                let fresh = if age < LIVE_SECS {
                    "live"
                } else if age < RECENT_SECS {
                    "recent"
                } else {
                    "stale"
                };
                let rank = match a.state {
                    State::Waiting => 0,
                    State::Failed => 1,
                    State::Working if quiet || looping => 1,
                    State::Working => 2,
                    State::Idle => 3,
                    State::Done => 4,
                };
                let mut v = json!({
                    "key": a.key,
                    "provider": a.provider,
                    "session": a.session,
                    "parent": a.parent,
                    "sub": a.sub,
                    "folder": a.folder,
                    "place": place(&a.folder),
                    "branch": a.branch,
                    "state": a.state,
                    "why": a.why,
                    "tool": a.tool,
                    "detail": a.detail,
                    "first_at": a.first_at,
                    "last_at": a.last_at,
                    "state_at": a.state_at,
                    "tools": a.tools,
                    "failures": a.failures,
                    "quiet": quiet,
                    "looping": looping,
                    "fresh": fresh,
                    "needs_you": a.state == State::Waiting || a.state == State::Failed || quiet || looping,
                    "steps": a.steps,
                });
                if let (Value::Object(m), Value::Object(l)) = (&mut v, self.resolve(a)) {
                    m.extend(l);
                }
                let root = Self::root_of(&a.key);
                let control = self.agents.iter().any(|x| x.key == root && x.control);
                let c = self.controls.get(root);
                v["control"] = json!(control);
                v["asks"] = self
                    .asks
                    .iter()
                    .filter(|x| x.key == a.key && x.open(now))
                    .map(|x| json!({"id": x.id, "tool": x.tool, "text": x.text, "cut": x.cut, "at": x.at}))
                    .collect();
                v["terminal"] =
                    json!(self.agents.iter().any(|x| x.key == root && x.terminal.is_some()));
                v["paused"] = json!(c.is_some_and(|c| c.paused));
                v["stopping"] = json!(c.is_some_and(|c| c.stop));
                v["peek"] = json!(control && a.parent.is_none() && a.transcript.is_some());
                if a.parent.is_none() {
                    v["notes"] = json!(c.map(|c| c.notes.clone()).unwrap_or_default());
                }
                (rank, u64::MAX - a.last_at, v)
            })
            .collect();
        agents.sort_by_key(|x| (x.0, x.1));
        let mut counts = BTreeMap::<&str, usize>::new();
        for a in &self.agents {
            let k = match a.state {
                State::Working => "working",
                State::Waiting => "waiting",
                State::Idle => "idle",
                State::Done => "done",
                State::Failed => "failed",
            };
            *counts.entry(k).or_default() += 1;
        }
        let needs_you = agents.iter().filter(|a| a.2["needs_you"] == true).count();
        let mut folders: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for a in &self.agents {
            folders.entry(&a.folder).or_default().push(&a.key);
        }
        let folders: Vec<Value> = folders
            .into_iter()
            .map(|(f, keys)| {
                let l = self.labels.get(&format!("folder:{f}"));
                json!({"folder": f, "place": place(f), "agents": keys, "label": l})
            })
            .collect();
        let mut timeline: Vec<Value> = self
            .agents
            .iter()
            .flat_map(|a| a.steps.iter().map(move |s| (a, s)))
            .map(|(a, s)| json!({"key": a.key, "at": s.at, "event": s.event, "tool": s.tool, "detail": s.detail}))
            .collect();
        timeline.sort_by_key(|s| std::cmp::Reverse(s["at"].as_u64().unwrap_or(0)));
        timeline.truncate(60);
        json!({
            "agents": agents.into_iter().map(|a| a.2).collect::<Vec<_>>(),
            "folders": folders,
            "timeline": timeline,
            "counts": counts,
            "needs_you": needs_you,
            "sprites": SPRITES,
            "colors": COLORS,
            "now": now,
        })
    }
}

fn set_state(a: &mut Agent, s: State, now: u64) {
    if a.state != s {
        a.state = s;
        a.state_at = now;
    }
}
