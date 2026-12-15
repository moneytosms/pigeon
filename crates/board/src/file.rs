//! A roadmap kept as a Markdown checklist in a local file. Headings split it
//! into lanes; only checklist lines become items.
use crate::{Item, Lane, MAX_ITEMS, MAX_NAME, MAX_TEXT, State, clean};

pub const MAX_FILE: u64 = 256 * 1024;

fn heading(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let hashes = t.bytes().take_while(|b| *b == b'#').count();
    (1..=6)
        .contains(&hashes)
        .then(|| t[hashes..].strip_prefix(' '))
        .flatten()
        .map(|h| h.trim().trim_end_matches('#').trim())
        .filter(|h| !h.is_empty())
}

fn task(line: &str) -> Option<(State, &str)> {
    let t = line.trim_start();
    let rest = t
        .strip_prefix("- ")
        .or_else(|| t.strip_prefix("* "))
        .or_else(|| t.strip_prefix("+ "))
        .or_else(|| {
            let digits = t.bytes().take_while(u8::is_ascii_digit).count();
            (digits > 0)
                .then(|| {
                    t[digits..]
                        .strip_prefix(". ")
                        .or(t[digits..].strip_prefix(") "))
                })
                .flatten()
        })?;
    let rest = rest.trim_start();
    let mark = rest.get(..3)?;
    let state = match mark {
        "[ ]" => State::Open,
        "[x]" | "[X]" => State::Done,
        "[/]" | "[-]" | "[~]" => State::InProgress,
        _ => return None,
    };
    let text = rest[3..].trim();
    (!text.is_empty()).then_some((state, text))
}

/// Lanes from Markdown text. Items before the first heading belong to a lane
/// named after the goal. Headings without tasks make no lane.
pub fn lanes(goal: &str, name: &str, text: &str) -> Vec<Lane> {
    let mut out: Vec<Lane> = vec![];
    let mut current = Lane {
        goal: goal.into(),
        name: clean(name, MAX_NAME),
        items: vec![],
        error: None,
        prs_open: None,
    };
    let mut total = 0;
    let mut fence = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~") {
            fence = !fence;
            continue;
        }
        if fence {
            continue;
        }
        if let Some(h) = heading(line) {
            let next = Lane {
                goal: goal.into(),
                name: clean(h, MAX_NAME),
                items: vec![],
                error: None,
                prs_open: None,
            };
            let done = std::mem::replace(&mut current, next);
            if !done.items.is_empty() {
                out.push(done);
            }
        } else if let Some((state, t)) = task(line) {
            if total >= MAX_ITEMS {
                continue;
            }
            total += 1;
            current.items.push(Item {
                key: format!("line-{total}"),
                title: clean(t, MAX_TEXT),
                state,
                url: None,
                number: None,
                assignees: vec![],
                updated_at: None,
                closed_at: None,
                labels: vec![],
            });
        }
    }
    if !current.items.is_empty() {
        out.push(current);
    }
    out
}
