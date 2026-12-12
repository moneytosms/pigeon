//! Bounded, event-driven terminal view. The same Chat authorizes every send.
use super::{Chat, Delivery, Error, MAX_LINE, Outcome};
use crossterm::{
    cursor::{MoveTo, Show},
    event::{
        DisableBracketedPaste, EnableBracketedPaste, Event, EventStream, KeyCode, KeyEventKind,
        KeyModifiers,
    },
    execute, queue,
    style::{Attribute, Print, SetAttribute},
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use futures_util::StreamExt;
use std::{
    collections::VecDeque,
    io::{self, Write},
};
use unicode_width::UnicodeWidthChar;

struct Screen;
impl Screen {
    fn enter() -> io::Result<Self> {
        let guard = Self;
        terminal::enable_raw_mode()?;
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            EnableBracketedPaste,
            Show
        )?;
        Ok(guard)
    }
}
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

fn inert(c: char) -> bool {
    !c.is_control()
        && !matches!(c, '\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
}

fn cells(c: char) -> usize {
    c.width().unwrap_or(0)
}

fn fit(s: &str, width: usize, tail: bool) -> &str {
    let mut left = width;
    if tail {
        for (i, c) in s.char_indices().rev() {
            if cells(c) > left {
                return &s[i + c.len_utf8()..];
            }
            left -= cells(c);
        }
    } else {
        for (i, c) in s.char_indices() {
            if cells(c) > left {
                return &s[..i];
            }
            left -= cells(c);
        }
    }
    s
}

#[derive(Default)]
struct View {
    history: VecDeque<String>,
    draft: String,
    receipt: String,
    pending: usize,
    notice: &'static str,
    scroll: usize,
    tiny: bool,
}
impl View {
    fn add(&mut self, name: &str, body: &str) {
        if self.history.len() >= 100 {
            self.history.pop_front();
        }
        let safe: String = body.chars().filter(|&c| inert(c)).collect();
        self.history.push_back(format!("{name}: {safe}"));
    }

    fn draw(&mut self, full: bool) -> io::Result<()> {
        let (cols, rows) = terminal::size()?;
        let rows = rows.min(120);
        let width = usize::from(cols.saturating_sub(1).min(240));
        self.tiny = width < 16 || rows < 5;
        let mut out = io::stdout().lock();
        if full {
            queue!(out, MoveTo(0, 0), Clear(ClearType::All))?;
            if self.tiny {
                queue!(out, Print(fit("Resize | Esc", width, false)))?;
                return out.flush();
            }
            let header = format!(
                "#general  |  Pending: {}  |  {}  |  Local pair",
                self.pending, self.receipt
            );
            queue!(
                out,
                SetAttribute(Attribute::Bold),
                Print(fit(&header, width, false)),
                SetAttribute(Attribute::Reset)
            )?;
            let mut row = rows - 3;
            for entry in self.history.iter().rev().skip(self.scroll) {
                let mut lines = Vec::new();
                let mut rest = entry.as_str();
                while !rest.is_empty() {
                    let line = fit(rest, width, false);
                    lines.push(line);
                    rest = &rest[line.len()..];
                }
                for line in lines.into_iter().rev() {
                    queue!(out, MoveTo(0, row), Print(line))?;
                    row -= 1;
                    if row == 0 {
                        break;
                    }
                }
                if row == 0 {
                    break;
                }
            }
        }
        if self.tiny {
            return Ok(());
        }
        let hint = if !self.notice.is_empty() {
            self.notice
        } else if self.scroll != 0 {
            "History | End: latest"
        } else {
            "Enter send   /help   Esc leave   PgUp history"
        };
        queue!(
            out,
            MoveTo(0, rows - 2),
            Clear(ClearType::CurrentLine),
            Print(fit(hint, width, false)),
            MoveTo(0, rows - 1),
            Clear(ClearType::CurrentLine),
            Print("> "),
            Print(fit(&self.draft, width - 2, true))
        )?;
        out.flush()
    }

    fn edit(&mut self, ev: Event, busy: bool) -> Action {
        let Event::Key(k) = ev else {
            if self.tiny {
                return Action::Edit;
            }
            if let Event::Paste(text) = ev {
                if text.chars().all(inert) && self.draft.len() + text.len() <= MAX_LINE {
                    self.draft.push_str(&text);
                } else {
                    self.notice = "Paste rejected: one line, 4096 bytes maximum.";
                }
            }
            return Action::Edit;
        };
        if k.kind == KeyEventKind::Release {
            return Action::Edit;
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        self.notice = "";
        match k.code {
            KeyCode::Esc => return Action::Exit,
            KeyCode::Char('c' | 'd') if ctrl => return Action::Exit,
            _ if self.tiny => return Action::Edit,
            KeyCode::Char('u') if ctrl => self.draft.clear(),
            KeyCode::PageUp => {
                self.scroll = (self.scroll + 1).min(self.history.len().saturating_sub(1))
            }
            KeyCode::PageDown => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::End => self.scroll = 0,
            KeyCode::Backspace => {
                self.draft.pop();
            }
            KeyCode::Enter if busy => self.notice = "Sending. Draft kept. Esc to leave.",
            KeyCode::Enter => {
                self.scroll = 0;
                return Action::Line(std::mem::take(&mut self.draft));
            }
            KeyCode::Char(c) if !ctrl && inert(c) => {
                if self.draft.len() + c.len_utf8() <= MAX_LINE {
                    self.draft.push(c);
                } else {
                    self.notice = "4096 byte limit";
                }
            }
            _ => {}
        }
        Action::Edit
    }
}

enum Action {
    Edit,
    Exit,
    Line(String),
}

const TERMINAL: &str = "Terminal unavailable. Omit --tui to use plain mode.";
type Keys = EventStream;

async fn in_flight(
    view: &mut View,
    keys: &mut Keys,
    sending: bool,
    op: impl Future<Output = Result<String, Error>>,
) -> Outcome<bool> {
    tokio::pin!(op);
    view.receipt = "Sending".into();
    loop {
        view.draw(true).map_err(|_| TERMINAL)?;
        tokio::select! {
            result = &mut op => {
                match result {
                    Ok(receipt) => { view.receipt=receipt; return Ok(true); }
                    Err(Error::Full | Error::Invalid) => {
                        view.receipt="Not sent".into();
                        if sending && let Some(last)=view.history.back_mut() && let Some(text)=last.strip_prefix("You: ") {
                            *last=format!("Unsent: {text}");
                        }
                        return Ok(true);
                    }
                    Err(_) => return Err("Delivery stopped."),
                }
            }
            key = keys.next() => {
                if matches!(view.edit(key.ok_or(TERMINAL)?.map_err(|_|TERMINAL)?,true), Action::Exit) {return Ok(false);}
            }
        }
    }
}

pub(super) async fn run(chat: &mut Chat, peer: &str) -> Outcome<()> {
    let _screen = Screen::enter().map_err(|_| TERMINAL)?;
    // EventStream wakes for input and SIGWINCH; dropping it stops the reader.
    let mut keys = EventStream::new();
    let mut view = View {
        receipt: "Ready".into(),
        ..View::default()
    };
    loop {
        view.draw(true).map_err(|_| TERMINAL)?;
        let action = loop {
            let old = view.scroll;
            let ev = tokio::select! {
                msg = chat.receive() => {
                    view.add(peer, &msg.map_err(|_| "Room closed or expired.")?);
                    break Action::Edit;
                }
                key = keys.next() => key.ok_or(TERMINAL)?.map_err(|_|TERMINAL)?,
            };
            let resized = matches!(ev, Event::Resize(..));
            let action = view.edit(ev, false);
            if resized || old != view.scroll || !matches!(action, Action::Edit) {
                break action;
            }
            view.draw(false).map_err(|_| TERMINAL)?;
        };
        let line = match action {
            Action::Edit => continue,
            Action::Exit => break,
            Action::Line(line) => line,
        };
        match line.as_str() {
            "/leave" | "/quit" => break,
            "/revoke" if peer == "Guest" => {
                chat.revoke()
                    .map_err(|_| "Revocation failed. Closing locally.")?;
                break;
            }
            "/pending" => {}
            "/retry" => {
                if !in_flight(&mut view, &mut keys, false, async {
                    chat.retry().await.map(|n| format!("Confirmed: {n}"))
                })
                .await?
                {
                    break;
                }
            }
            s if s.starts_with('/') && !s.starts_with("//") => {
                view.notice = if peer == "Guest" {
                    "/retry /quit /pending /revoke //literal"
                } else {
                    "/retry /quit /pending //literal"
                };
            }
            s if s.trim().is_empty() => continue,
            s => {
                let body = s.strip_prefix('/').unwrap_or(s);
                view.add("You", body);
                if !in_flight(&mut view, &mut keys, true, async {
                    chat.send(body).await.map(|status| match status {
                        Delivery::Delivered => "Delivered".into(),
                        Delivery::Queued => "Queued".into(),
                    })
                })
                .await?
                {
                    break;
                }
            }
        }
        view.pending = chat.pending().map_err(|_| "Queue unavailable.")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEvent;

    #[test]
    fn clips_by_cell_and_does_not_interpret_peer_controls() {
        assert_eq!(fit("ab界cd", 3, false), "ab");
        assert_eq!(fit("ab界cd", 4, true), "界cd");
        assert_eq!(fit("e\u{301}界", 1, false), "e\u{301}");
        let mut view = View::default();
        for _ in 0..104 {
            view.add("Host", "/quit\n\x1b[2J\u{202e}hello");
        }
        assert_eq!(view.history.len(), 100);
        assert_eq!(view.history[0], "Host: /quit[2Jhello");
    }

    #[test]
    fn keeps_draft_during_send_resize_and_invalid_pastes() {
        let mut view = View::default();
        let enter = Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        view.edit(Event::Paste("你好".into()), false);
        view.edit(Event::Paste("a\n/quit".into()), false);
        view.edit(Event::Paste("x".repeat(MAX_LINE)), false);
        view.edit(Event::Resize(12, 3), true);
        assert!(matches!(view.edit(enter.clone(), true), Action::Edit));
        assert!(matches!(view.edit(enter, false), Action::Line(s) if s == "你好"));
        assert!(view.draft.is_empty());
    }
}
