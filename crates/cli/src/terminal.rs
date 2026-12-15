//! A presentation client only. Approval, naming and membership are daemon operations.
use super::commands::{clean, ensure, message, version_note};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{
        self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEventKind,
        KeyModifiers,
    },
    execute, queue,
    style::{Attribute, Print, SetAttribute},
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use pigeon_daemon::ipc::request;
use serde_json::{Value, json};
use std::{
    io::{self, IsTerminal, Write},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

const HELP: &[&str] = &[
    "Keys",
    "  Enter Send   Shift+Enter or Ctrl+J New line   PgUp/PgDn Scroll   Esc Back",
    "  F1 Help   F2 Your name   F3 Join with a link   F4 Switch room",
    "  F5 Ask a teammate's pigeon (or type @ in an empty message)",
    "  F6 Requests for you   F7 Join requests   F8 Trust   F9 New invite",
    "  F10 Pause or resume automatic replies",
    "Commands (type them, then Enter)",
    "  /help /name /join /rooms /ask /inbox /pending /trust /invite /pause /quit",
    "  Start with // to send a message that begins with /.",
    "Leaving",
    "  Ctrl+C or /quit closes the TUI. Your daemon keeps running; stop it with pigeon daemon stop.",
    "Your pigeon",
    "  Bind a project first: pigeon bind --room ROOM --provider ID --project PATH",
    "  F6 then Ctrl+G prepares a private draft. Edit it, then Ctrl+S publishes or Ctrl+D declines.",
    "More help: pigeon --help, or moneytosms.github.io/pigeon/guide/",
];

struct Screen;
impl Drop for Screen {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            SetAttribute(Attribute::Reset),
            DisableBracketedPaste,
            Show,
            LeaveAlternateScreen
        );
        let _ = terminal::disable_raw_mode();
    }
}

fn plain(v: &Value, key: &str) -> String {
    clean(v[key].as_str().unwrap_or(""))
}
fn clip(s: &str, width: usize, tail: bool) -> String {
    let mut left = width;
    if tail {
        for (i, c) in s.char_indices().rev() {
            let w = c.width().unwrap_or(0);
            if w > left {
                return s[i + c.len_utf8()..]
                    .trim_start_matches(|c: char| c.width() == Some(0))
                    .to_owned();
            }
            left -= w;
        }
    } else {
        for (i, c) in s.char_indices() {
            let w = c.width().unwrap_or(0);
            if w > left {
                return s[..i].to_owned();
            }
            left -= w;
        }
    }
    s.to_owned()
}
fn slot(width: usize, text: &str, mine: bool) -> String {
    let line = clip(text, width, false);
    if mine {
        format!("{}{}", " ".repeat(width.saturating_sub(line.width())), line)
    } else {
        line
    }
}

fn request_state(row: &Value, rows: &[Value], now: u64) -> &'static str {
    if row["kind"] != "human" || row["mine"] != true || !row["target"].is_string() {
        return "";
    }
    if rows.iter().any(|r| {
        r["room"] == row["room"]
            && r["author"] == row["target"]
            && r["reply_to"] == row["id"]
            // A reply in person from the target answers the question too.
            && (r["kind"] == "pigeon" || r["kind"] == "ask_status" || r["kind"] == "human")
    }) {
        return "";
    }
    if now.saturating_sub(row["at"].as_u64().unwrap_or(now)) >= 900 {
        " · expired"
    } else if row["delivered"] == false {
        ""
    } else {
        " · checking"
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Chat,
    Help,
    Name,
    Join,
    Rooms,
    Mention,
    Pending,
    Inbox,
    Review,
    Trust,
    Link,
    Pause,
}
impl Mode {
    fn hint(self) -> &'static str {
        match self {
            Self::Chat => {
                "F1 Help   /help Commands   @ Ask   F3 Join   F4 Rooms   F9 Invite   Ctrl+C Quit"
            }
            Self::Help => "Esc Back   PgUp/PgDn Scroll",
            Self::Name => "Your name · Enter to save · Esc Cancel",
            Self::Join => "Paste invite · Enter to join · Esc Cancel",
            Self::Rooms => "Rooms · ↑ ↓ move · Enter to open",
            Self::Mention => "Ask whose pigeon? · ↑ ↓ move · Enter to choose",
            Self::Pending => "Join requests · ↑ ↓ move · A Approve · D Decline",
            Self::Inbox => "Private requests · ↑ ↓ move · Enter to review",
            Self::Review => "Ctrl+G Draft · Edit · Ctrl+S Send · Ctrl+D Decline · Esc Back",
            Self::Trust => "Trust for this project · ↑ ↓ move · Ctrl+T Allow · Ctrl+D Revoke",
            Self::Link => "Private invite · Esc Hide · share only with the right person",
            Self::Pause => "Ctrl+P Pause all auto-replies · Ctrl+R Resume · Esc Back",
        }
    }
}

struct View {
    room: String,
    mode: Mode,
    rows: Vec<Value>,
    roster: Value,
    choices: Vec<Value>,
    selected: usize,
    scroll: usize,
    draft: String,
    pasted: bool,
    now: u64,
    edit: String,
    notice: String,
    target: Option<(String, String)>,
    review: Option<Value>,
    /// Quiet update hint from the daemon's status, if any.
    update: Option<String>,
}
impl View {
    fn new(room: String) -> Self {
        Self {
            room,
            mode: Mode::Chat,
            rows: Vec::new(),
            roster: Value::Null,
            choices: Vec::new(),
            selected: 0,
            scroll: 0,
            draft: String::new(),
            pasted: false,
            now: 0,
            edit: String::new(),
            notice: String::new(),
            target: None,
            review: None,
            update: None,
        }
    }
    fn reset(&mut self, mode: Mode) {
        self.mode = mode;
        self.edit.clear();
        self.choices.clear();
        self.selected = 0;
        self.review = None;
        self.notice.clear();
        self.scroll = 0;
    }
    fn switch(&mut self, room: String) {
        self.reset(Mode::Chat);
        self.room = room;
        self.draft.clear();
        self.pasted = false;
        self.rows.clear();
        self.roster = Value::Null;
        self.target = None;
    }
    fn empty_hint(&self) -> &'static [&'static str] {
        let alone = self.roster["members"]
            .as_array()
            .is_none_or(|m| m.len() <= 1);
        if self.room == "local" {
            &[
                "This is your Local room. What you write here stays on this device.",
                "Press F9 to create a shared room and an invite, or F3 to join with a link.",
                "Press F1 or type /help for every key and command.",
            ]
        } else if self.roster["state"] == "pending" {
            &["Waiting for the host to approve you. Keep Pigeon running."]
        } else if self.roster["owner"] == true && alone {
            &[
                "No messages yet, and you're the only member.",
                "Press F9 for a one-use invite. Share it privately, then approve them with F7.",
            ]
        } else {
            &["No messages yet. Type below and press Enter to send."]
        }
    }
    fn empty_list(&self) -> &'static str {
        match self.mode {
            Mode::Mention => "No teammates to ask here yet. Press Esc, then F9 to invite someone.",
            Mode::Pending => "No one is waiting to join this room.",
            Mode::Inbox => "No requests waiting for you in this room.",
            Mode::Trust => "No teammates in this room yet.",
            _ => "Nothing here yet.",
        }
    }
    fn header(&self) -> String {
        let name = plain(&self.roster, "name");
        let room = if self.room == "local" {
            "Local".to_owned()
        } else if name.is_empty() {
            clean(&self.room)
        } else {
            name
        };
        let mut title = format!("Pigeon · {room}");
        let state = plain(&self.roster, "state");
        if !state.is_empty() && state != "open" {
            title.push_str(&format!(" · {state}"));
            if self.roster["direct"] == true {
                title.push_str(" · direct to members");
            }
        }
        let note = version_note(&self.roster);
        if !note.is_empty() {
            title.push_str(&format!(" · {note}"));
        }
        let n = self.roster["pending"].as_array().map_or(0, Vec::len);
        if n > 0 {
            title.push_str(&format!(" · F7 Join requests: {n}"));
        }
        if self.update.is_some() {
            title.push_str(" · Update available: pigeon update");
        }
        title
    }
    fn recipient(&self, row: &Value) -> String {
        let Some(target) = row["target"].as_str() else {
            return String::new();
        };
        let name = if self.roster["mine"] == target {
            "you"
        } else {
            self.roster["members"]
                .as_array()
                .and_then(|ms| ms.iter().find(|m| m["id"] == target))
                .and_then(|m| m["name"].as_str())
                .unwrap_or("former member")
        };
        format!(" · @{}", clean(name))
    }
    fn refresh(&mut self) -> Result<(), String> {
        if self.room != "local" {
            self.roster = request(&json!({"op":"members","room":self.room}))?;
            if self.notice == "Waiting for host approval" && self.roster["state"] != "pending" {
                self.notice.clear();
            }
        }
        let data = request(&json!({"op":"tail","room":self.room,"limit":100}))?;
        self.rows = data.as_array().ok_or("unexpected timeline")?.clone();
        // The open room shows its newest messages, so it counts as read.
        if self.mode == Mode::Chat
            && self.roster["unread"].as_u64().is_some_and(|n| n > 0)
            && let Some(last) = self.rows.last()
        {
            request(&json!({"op":"read","room":self.room,"through":last["id"]}))?;
        }
        self.now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        Ok(())
    }
    fn open(&mut self, mode: Mode) -> Result<(), String> {
        self.reset(mode);
        let result = match mode {
            Mode::Rooms => request(&json!({"op":"rooms"}))?,
            Mode::Mention | Mode::Pending | Mode::Trust => {
                let room = request(&json!({"op":"members","room":self.room}))?;
                let key = if mode == Mode::Pending {
                    "pending"
                } else {
                    "members"
                };
                let settings = if mode == Mode::Trust {
                    request(&json!({"op":"ask_settings","room":self.room}))?
                } else {
                    Value::Null
                };
                if mode == Mode::Trust && settings["configured"] != true {
                    self.notice = "Use pigeon bind to select a project first".into();
                    return Ok(());
                }
                Value::Array(
                    room[key]
                        .as_array()
                        .ok_or("unavailable roster")?
                        .iter()
                        .filter(|m| {
                            m["id"] != room["mine"] && (mode == Mode::Pending || m["guest"] != true)
                        })
                        .cloned()
                        .map(|mut m| {
                            if mode == Mode::Trust {
                                let trusted = settings["trusted"]
                                    .as_array()
                                    .is_some_and(|v| v.contains(&m["id"]));
                                m["state"] =
                                    json!(if trusted { "Trusted" } else { "Review first" });
                            }
                            m
                        })
                        .collect(),
                )
            }
            Mode::Inbox => {
                let mut inbox = request(&json!({"op":"ask_inbox","room":self.room}))?;
                let room = request(&json!({"op":"members","room":self.room}))?;
                let members = room["members"].as_array().ok_or("unavailable roster")?;
                for item in inbox.as_array_mut().ok_or("unexpected inbox")? {
                    let label = members
                        .iter()
                        .find(|m| m["id"] == item["asker"])
                        .and_then(|m| m["name"].as_str())
                        .unwrap_or("Former member");
                    item["name"] = json!(label);
                }
                inbox
            }
            Mode::Link => {
                let invite = request(&json!({"op":"invite","room":self.room}))?;
                let room = invite["room"].as_str().ok_or("invalid room")?;
                if room != self.room {
                    self.switch(room.to_owned());
                    self.mode = mode;
                }
                self.edit = invite["link"]
                    .as_str()
                    .ok_or("no invite returned")?
                    .to_owned();
                return Ok(());
            }
            _ => return Ok(()),
        };
        self.choices = result.as_array().ok_or("unexpected response")?.clone();
        if mode == Mode::Rooms && !self.choices.iter().any(|c| c["id"] == "local") {
            self.choices
                .insert(0, json!({"id":"local","name":"Local","state":"open"}));
        }
        Ok(())
    }
    /// Typed slash commands only navigate. They never send, approve, decline
    /// or trust, and a draft that holds pasted text is always sent as text.
    fn slash(&mut self) -> Result<Option<bool>, String> {
        if self.mode != Mode::Chat || self.pasted || !self.draft.starts_with('/') {
            return Ok(None);
        }
        if let Some(text) = self.draft.strip_prefix("//") {
            self.draft = format!("/{text}");
            return Ok(None);
        }
        let word = self.draft[1..].trim().to_ascii_lowercase();
        let mode = match word.as_str() {
            "quit" | "exit" | "q" => return Ok(Some(false)),
            "help" | "?" | "keys" => Mode::Help,
            "name" => Mode::Name,
            "join" => Mode::Join,
            "rooms" | "room" | "switch" => Mode::Rooms,
            "ask" => Mode::Mention,
            "inbox" | "requests" => Mode::Inbox,
            "pending" | "approve" => Mode::Pending,
            "trust" => Mode::Trust,
            "invite" => Mode::Link,
            "pause" => Mode::Pause,
            _ => {
                self.notice = format!(
                    "Unknown command {}. Type /help, or start with // to send text that begins with /",
                    clip(
                        &clean(self.draft.split_whitespace().next().unwrap_or("/")),
                        24,
                        false
                    )
                );
                return Ok(Some(true));
            }
        };
        self.draft.clear();
        self.open(mode)?;
        Ok(Some(true))
    }
    fn chosen(&self) -> Result<&Value, String> {
        self.choices
            .get(self.selected)
            .ok_or_else(|| "nothing selected".into())
    }
    fn append(&mut self, s: &str) {
        let field = match self.mode {
            Mode::Chat => &mut self.draft,
            Mode::Join | Mode::Name | Mode::Review => &mut self.edit,
            _ => return,
        };
        if s.len() + field.len() > 4096 || s.chars().any(|c| c.is_control() && c != '\n') {
            self.notice = "Too long or unsupported control character".into();
            return;
        }
        field.push_str(s);
    }
    fn submit(&mut self) -> Result<(), String> {
        match self.mode {
            Mode::Chat => {
                if self.draft.trim().is_empty() {
                    return Ok(());
                }
                if self.target.is_some() && self.draft.len() > 1000 {
                    return Err("Shorten your question to 1,000 bytes".into());
                }
                let mut req = json!({"op":"send","room":self.room,"text":self.draft});
                if let Some((id, _)) = &self.target {
                    req["target"] = json!(id);
                }
                request(&req)?;
                self.draft.clear();
                self.pasted = false;
                self.target = None;
                self.scroll = 0;
            }
            Mode::Name => {
                request(&json!({"op":"profile","name":self.edit}))?;
                self.reset(Mode::Chat);
            }
            Mode::Join => {
                let v = request(&json!({"op":"join","link":self.edit.trim()}))?;
                self.switch(v["room"].as_str().ok_or("missing room")?.to_string());
                self.notice = "Waiting for host approval".into();
            }
            Mode::Rooms => {
                let id = plain(self.chosen()?, "id");
                self.switch(id);
            }
            Mode::Mention => {
                let member = self.chosen()?;
                self.target = Some((plain(member, "id"), plain(member, "name")));
                self.reset(Mode::Chat);
            }
            Mode::Inbox => {
                let item = self.chosen()?.clone();
                self.reset(Mode::Review);
                self.edit = item["answer"].as_str().unwrap_or("").to_owned();
                self.review = Some(item);
            }
            Mode::Review => self.append("\n"),
            _ => {}
        }
        Ok(())
    }
    fn decide(&mut self, accept: bool) -> Result<(), String> {
        let op = match self.mode {
            Mode::Pending => {
                json!({"op":if accept {"approve"} else {"decline"},"room":self.room,"member":self.chosen()?["id"]})
            }
            Mode::Trust => {
                json!({"op":"ask_trust","room":self.room,"member":self.chosen()?["id"],"enabled":accept})
            }
            Mode::Pause => json!({"op":"ask_pause","paused":accept}),
            Mode::Review => {
                let item = self.review.as_ref().ok_or("select a request")?;
                let mut value = json!({"op":"ask_review","request_id":item["request_id"],"decision":if accept {"approve"}else{"decline"}});
                if accept {
                    if self.edit.trim().is_empty() {
                        return Err("enter a reply first".into());
                    }
                    value["text"] = json!(self.edit);
                }
                value
            }
            _ => return Ok(()),
        };
        let done = match (self.mode, accept) {
            (Mode::Pending, true) => "Approved. They can read and write here now.",
            (Mode::Pending, false) => "Declined.",
            (Mode::Trust, true) => "Trusted. Your pigeon may answer them automatically.",
            (Mode::Trust, false) => "Trust removed. You'll review their questions first.",
            (Mode::Pause, true) => "Automatic replies paused everywhere. F10 then Ctrl+R resumes.",
            (Mode::Pause, false) => "Automatic replies resumed.",
            (_, true) => "Published to the room.",
            (_, false) => "Declined.",
        };
        request(&op)?;
        self.reset(Mode::Chat);
        self.notice = done.into();
        Ok(())
    }
    fn event(&mut self, event: Event) -> Result<bool, String> {
        let key = match event {
            Event::Paste(s) => {
                if self.mode == Mode::Join {
                    // A terminal selection may include hard wraps. The daemon
                    // still validates the complete canonical invitation.
                    self.append(&s.split_ascii_whitespace().collect::<String>());
                } else {
                    self.append(&s.replace("\r\n", "\n"));
                    if self.mode == Mode::Chat && !self.draft.is_empty() {
                        self.pasted = true;
                    }
                }
                return Ok(true);
            }
            Event::Key(k) if k.kind == KeyEventKind::Press => k,
            _ => return Ok(true),
        };
        self.notice.clear();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('c') if ctrl => return Ok(false),
            KeyCode::Esc => {
                if self.mode == Mode::Chat {
                    self.target = None;
                }
                self.reset(Mode::Chat);
            }
            KeyCode::F(n) if self.mode == Mode::Chat => {
                let options = [
                    Mode::Help,
                    Mode::Name,
                    Mode::Join,
                    Mode::Rooms,
                    Mode::Mention,
                    Mode::Inbox,
                    Mode::Pending,
                    Mode::Trust,
                    Mode::Link,
                    Mode::Pause,
                ];
                if let Some(mode) = options.get(n.saturating_sub(1) as usize) {
                    self.open(*mode)?;
                }
            }
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => {
                self.selected = (self.selected + 1).min(self.choices.len().saturating_sub(1))
            }
            KeyCode::PageUp => self.scroll = self.scroll.saturating_add(4).min(4096),
            KeyCode::PageDown => self.scroll = self.scroll.saturating_sub(4),
            KeyCode::Char('a' | 'd') if self.mode == Mode::Pending => {
                self.decide(key.code == KeyCode::Char('a'))?
            }
            KeyCode::Char('g') if self.mode == Mode::Review && ctrl => {
                let item = self.review.as_ref().ok_or("select a request")?;
                request(
                    &json!({"op":"ask_review","request_id":item["request_id"],"decision":"prepare"}),
                )?;
                self.reset(Mode::Chat);
                self.notice = "Draft requested. Open F6 to review.".into();
            }
            KeyCode::Char('s' | 'd') if self.mode == Mode::Review && ctrl => {
                self.decide(key.code == KeyCode::Char('s'))?
            }
            KeyCode::Char('t' | 'd') if self.mode == Mode::Trust && ctrl => {
                self.decide(key.code == KeyCode::Char('t'))?
            }
            KeyCode::Char('p' | 'r') if self.mode == Mode::Pause && ctrl => {
                self.decide(key.code == KeyCode::Char('p'))?
            }
            KeyCode::Char('@') if self.mode == Mode::Chat && self.draft.is_empty() => {
                self.open(Mode::Mention)?
            }
            KeyCode::Char('j') if ctrl => self.append("\n"),
            KeyCode::Char(c) if !ctrl => self.append(&c.to_string()),
            KeyCode::Enter if key.modifiers.contains(KeyModifiers::SHIFT) => self.append("\n"),
            KeyCode::Enter => match self.slash()? {
                Some(keep_going) => return Ok(keep_going),
                None => self.submit()?,
            },
            KeyCode::Backspace => match self.mode {
                Mode::Chat => {
                    if self.draft.pop().is_none() {
                        self.target = None;
                    }
                    if self.draft.is_empty() {
                        self.pasted = false;
                    }
                }
                Mode::Name | Mode::Join | Mode::Review => {
                    self.edit.pop();
                }
                _ => {}
            },
            _ => {}
        }
        Ok(true)
    }
    fn draw(&self) -> io::Result<()> {
        let (w, h) = terminal::size()?;
        let width = w.saturating_sub(1) as usize;
        if width < 10 || h < 5 {
            return execute!(
                io::stdout(),
                Clear(ClearType::All),
                MoveTo(0, 0),
                Print("Resize")
            );
        }
        let available = (h - 4) as usize;
        let mut out = io::stdout().lock();
        queue!(
            out,
            Hide,
            MoveTo(0, 0),
            Clear(ClearType::All),
            SetAttribute(Attribute::Bold),
            Print(clip(&self.header(), width, false)),
            SetAttribute(Attribute::Reset)
        )?;
        let mut lines = Vec::new();
        let wrap = |lines: &mut Vec<String>, text: &str, mine: bool| {
            let mut s = text;
            while !s.is_empty() {
                let part = clip(s, width, false);
                if part.is_empty() {
                    break;
                }
                s = &s[part.len()..];
                lines.push(slot(width, &part, mine));
            }
        };
        let mut input = String::new();
        match self.mode {
            Mode::Chat => {
                if self.rows.is_empty() {
                    for hint in self.empty_hint() {
                        wrap(&mut lines, hint, false);
                    }
                }
                for row in &self.rows {
                    let state = request_state(row, &self.rows, self.now);
                    wrap(
                        &mut lines,
                        &format!("{}{}{state}", message(row), self.recipient(row)),
                        row["mine"] == true,
                    );
                }
                if let Some((_, label)) = &self.target {
                    input = format!("@{label} ");
                }
                input.push_str(&clean(&self.draft));
            }
            Mode::Help => {
                for hint in HELP {
                    wrap(&mut lines, hint, false);
                }
            }
            Mode::Name => input = clean(&self.edit),
            Mode::Join => {
                input = if self.edit.is_empty() {
                    "Paste a link".into()
                } else {
                    "Invite entered (hidden)".into()
                }
            }
            Mode::Link => wrap(&mut lines, &clean(&self.edit), false),
            Mode::Review => {
                if let Some(item) = &self.review {
                    wrap(
                        &mut lines,
                        &format!(
                            "{} ({}): {}",
                            plain(item, "name"),
                            plain(item, "status"),
                            plain(item, "question")
                        ),
                        false,
                    );
                    wrap(&mut lines, &format!("Reply: {}", clean(&self.edit)), false);
                }
                input = clean(&self.edit);
            }
            Mode::Pause => lines.push("Pause affects every trusted project.".into()),
            _ => {
                for (i, v) in self.choices.iter().enumerate() {
                    let name = plain(v, "name");
                    let detail = if self.mode == Mode::Inbox {
                        format!("{} · {}", plain(v, "status"), plain(v, "question"))
                    } else if self.mode == Mode::Rooms {
                        rooms_detail(v)
                    } else {
                        let state = plain(v, "state");
                        match version_note(v) {
                            "" => state,
                            note if state.is_empty() => note.into(),
                            note => format!("{state} · {note}"),
                        }
                    };
                    let id = clip(&plain(v, "id"), 8, false);
                    lines.push(format!(
                        "{} {name} {id} {detail}",
                        if i == self.selected { "›" } else { " " }
                    ));
                }
                if self.choices.is_empty() {
                    wrap(&mut lines, self.empty_list(), false);
                }
            }
        }
        let end = if self.choices.is_empty() {
            lines
                .len()
                .saturating_sub(self.scroll)
                .max(available)
                .min(lines.len())
        } else {
            (self.selected + available).min(lines.len())
        };
        for (i, line) in lines[..end]
            .iter()
            .skip(end.saturating_sub(available))
            .enumerate()
        {
            queue!(
                out,
                MoveTo(0, 1 + i as u16),
                Print(clip(line, width, false))
            )?;
        }
        queue!(
            out,
            MoveTo(0, h - 3),
            Print(clip(&clean(&self.notice), width, false)),
            MoveTo(0, h - 1),
            Print(clip(self.mode.hint(), width, false)),
            MoveTo(0, h - 2),
            Print("> "),
            Print(clip(&input, width - 2, true)),
            Show
        )?;
        out.flush()
    }
}

fn rooms_detail(v: &Value) -> String {
    let count = |key: &str| v[key].as_u64().unwrap_or(0);
    match (count("unread"), count("mentions")) {
        (0, _) => plain(v, "state"),
        (n, 0) => format!("{} · {n} unread", plain(v, "state")),
        (n, m) => format!("{} · {n} unread, {m} for you", plain(v, "state")),
    }
}

pub fn run(room: String) -> Result<(), String> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("tui needs an interactive terminal".into());
    }
    ensure()?;
    let mut view = View::new(room);
    let status = request(&json!({"op":"status"}))?;
    if status["name"] == "" {
        view.reset(Mode::Name);
    }
    view.update = super::commands::update_hint(&status);
    terminal::enable_raw_mode().map_err(|_| "terminal unavailable")?;
    let _guard = Screen;
    execute!(io::stdout(), EnterAlternateScreen, EnableBracketedPaste)
        .map_err(|_| "cannot open terminal")?;
    let mut timer = Instant::now();
    let mut dirty = true;
    loop {
        if Instant::now() >= timer {
            if view.mode == Mode::Chat {
                let before = view.rows.clone();
                let old_roster = view.roster.clone();
                let now = view.now;
                match view.refresh() {
                    Ok(()) => {
                        dirty |= view.roster != old_roster
                            || view.rows != before
                            || view.rows.iter().any(|row| {
                                request_state(row, &view.rows, now)
                                    != request_state(row, &view.rows, view.now)
                            })
                    }
                    Err(e) => {
                        view.notice = e;
                        dirty = true;
                    }
                }
            }
            timer = Instant::now() + Duration::from_secs(1);
        }
        if dirty {
            view.draw().map_err(|_| "display lost")?;
            dirty = false;
        }
        if event::poll(timer.saturating_duration_since(Instant::now()))
            .map_err(|_| "terminal lost")?
        {
            let e = event::read().map_err(|_| "input lost")?;
            let enter = matches!(e,Event::Key(k) if k.code==KeyCode::Enter);
            match view.event(e) {
                Ok(false) => break,
                Err(err) => view.notice = err,
                _ => {}
            }
            if enter {
                timer = Instant::now();
            }
            dirty = true;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_recipient_can_complete_an_ask() {
        let q = json!({"id":"q","room":"r","mine":true,"at":10,"kind":"human","target":"a"});
        let mut r =
            json!({"reply_to":"q","room":"r","author":"b","kind":"ask_status","text":"declined"});
        assert_eq!(
            request_state(&q, std::slice::from_ref(&r), 909),
            " · checking"
        );
        assert_eq!(request_state(&q, &[], 910), " · expired");
        r["author"] = json!("a");
        assert_eq!(request_state(&q, std::slice::from_ref(&r), 910), "");
        assert!(message(&r).contains("request status: declined"));
        r["kind"] = json!("pigeon");
        assert_eq!(request_state(&q, std::slice::from_ref(&r), 910), "");
        r["kind"] = json!("human");
        assert_eq!(request_state(&q, std::slice::from_ref(&r), 909), "");
        r["author"] = json!("b");
        assert_eq!(request_state(&q, &[r], 909), " · checking");
    }
    #[test]
    fn distinguish_asks_from_plain_messages_and_unwrap_invites() {
        let mut view = View::new("room".into());
        view.roster = json!({"name":"Sprint","state":"open","mine":"x","members":[{"id":"y","name":"Ash"}],"pending":[{}]});
        assert_eq!(view.header(), "Pigeon · Sprint · F7 Join requests: 1");
        view.roster["compat"] = json!("host_outdated");
        assert_eq!(
            view.header(),
            "Pigeon · Sprint · The host's Pigeon is out of date · F7 Join requests: 1"
        );
        view.roster["compat"] = Value::Null;
        view.roster["state"] = json!("offline");
        view.roster["direct"] = json!(true);
        assert_eq!(
            view.header(),
            "Pigeon · Sprint · offline · direct to members · F7 Join requests: 1"
        );
        view.roster["state"] = json!("open");
        assert_eq!(view.header(), "Pigeon · Sprint · F7 Join requests: 1");
        assert_eq!(view.recipient(&json!({"target":"x"})), " · @you");
        assert_eq!(view.recipient(&json!({"target":"y"})), " · @Ash");
        assert_eq!(view.recipient(&json!({"text":"@Ash"})), "");
        view.reset(Mode::Join);
        view.event(Event::Paste("https://exam\r\nple.test/#token\n".into()))
            .unwrap();
        assert_eq!(view.edit, "https://example.test/#token");
    }
    #[test]
    fn typed_slash_commands_only_navigate() {
        let mut v = View::new("local".into());
        v.draft = "/help".into();
        assert_eq!(v.slash(), Ok(Some(true)));
        assert!(v.mode == Mode::Help && v.draft.is_empty());
        v.reset(Mode::Chat);
        v.draft = "/quit".into();
        assert_eq!(v.slash(), Ok(Some(false)));
        v.draft = "//shrug".into();
        assert_eq!(v.slash(), Ok(None));
        assert_eq!(v.draft, "/shrug");
        v.draft = "/approve all".into();
        assert_eq!(v.slash(), Ok(Some(true)));
        assert!(v.notice.starts_with("Unknown command /approve") && v.draft == "/approve all");
        // A pasted line is text, even when Enter follows.
        v.draft.clear();
        v.event(Event::Paste("/quit".into())).unwrap();
        assert_eq!(v.slash(), Ok(None));
        assert!(v.mode == Mode::Chat && v.draft == "/quit");
        v.switch("other".into());
        assert!(!v.pasted);
    }
    #[test]
    fn empty_states_point_to_the_next_step() {
        let mut v = View::new("local".into());
        assert!(v.empty_hint()[1].contains("F9"));
        v.room = "r".into();
        v.roster = json!({"owner":true,"members":[{"id":"me"}],"state":"open"});
        assert!(v.empty_hint()[1].contains("F9"));
        v.roster = json!({"owner":false,"members":[{},{}],"state":"open"});
        assert!(v.empty_hint()[0].contains("press Enter"));
        v.mode = Mode::Pending;
        assert_eq!(v.empty_list(), "No one is waiting to join this room.");
        assert!(HELP.iter().any(|l| l.contains("daemon keeps running")));
    }
    #[test]
    fn sides_and_controls() {
        assert_eq!(slot(9, "Hi", true), "       Hi");
        assert_eq!(slot(9, "Hi", false), "Hi");
        assert_eq!(slot(5, "猫猫猫", false), "猫猫");
        let row = json!({"name":"N\u{1b}]","kind":"pigeon","text":"ok\r\nthere"});
        assert_eq!(message(&row), "N�] · pigeon: ok�↵there");
        assert_eq!(rooms_detail(&json!({"state":"open"})), "open");
        assert_eq!(
            rooms_detail(&json!({"state":"open","unread":3,"mentions":0})),
            "open · 3 unread"
        );
        assert_eq!(
            rooms_detail(&json!({"state":"offline","unread":2,"mentions":1})),
            "offline · 2 unread, 1 for you"
        );
    }
    #[test]
    fn paste_never_dispatches_and_switch_clears_context() {
        let mut v = View::new("1".to_string());
        v.event(Event::Paste("@Ada\napprove\n".into())).unwrap();
        assert_eq!(v.mode as u8, Mode::Chat as u8);
        assert_eq!(v.draft, "@Ada\napprove\n");
        assert!(v.target.is_none());
        v.target = Some(("MEMBER".to_string(), "Ada".to_string()));
        v.switch("2".into());
        assert!(v.draft.is_empty() && v.target.is_none());
    }
}
