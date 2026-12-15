//! Roadmap board: goals, the items fetched for them and the views drawn from
//! them. Pure data and parsing; the daemon owns storage, timers and `gh`.
//! Nothing here reaches a room peer.
#![forbid(unsafe_code)]
pub mod agent;
pub mod file;
pub mod github;
pub mod metrics;
pub mod team;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const MAX_GOALS: usize = 20;
pub const MAX_ITEMS: usize = 1000;
pub const MAX_LIST_ITEMS: usize = 200;
pub const MAX_NAME: usize = 80;
pub const MAX_TEXT: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Open,
    InProgress,
    Done,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListItem {
    pub id: String,
    pub text: String,
    pub state: State,
    pub updated_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum Source {
    Milestone { repo: String, milestone: String },
    Label { repo: String, label: String },
    Repo { repo: String },
    Project { owner: String, number: u32 },
    File { path: String },
    List { items: Vec<ListItem> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Goal {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub source: Source,
    /// What the lane shows; empty means `metrics::DEFAULT`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub metrics: Vec<metrics::Metric>,
    /// A finish date someone typed, shown apart from the estimate and
    /// labelled as a guess.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guess: Option<Guess>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guess {
    pub text: String,
    pub at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    pub goals: Vec<Goal>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub key: String,
    pub title: String,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub number: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub assignees: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub updated_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub closed_at: Option<u64>,
    /// GitHub label names, for blocked and size metrics.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub labels: Vec<String>,
}

/// One lane on the board. A roadmap file can give one goal several lanes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lane {
    pub goal: String,
    pub name: String,
    pub items: Vec<Item>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub error: Option<String>,
    /// Open pull requests in the same milestone, label or repo.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub prs_open: Option<u64>,
}

/// Display text from any source: no control or direction-override
/// characters, bounded length, never empty.
pub fn clean(text: &str, max: usize) -> String {
    let s: String = text
        .chars()
        .map(|c| match c {
            '\n' | '\r' | '\t' => ' ',
            c if c.is_control()
                || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}') =>
            {
                '\u{fffd}'
            }
            c => c,
        })
        .collect();
    let s = s.trim();
    let mut out: String = s.chars().take(max).collect();
    if s.chars().count() > max {
        out.push('…');
    }
    if out.is_empty() {
        "Untitled".into()
    } else {
        out
    }
}

/// `owner/name` as GitHub allows it.
pub fn valid_repo(repo: &str) -> bool {
    let mut parts = repo.split('/');
    let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    valid_login(owner)
        && !name.is_empty()
        && name.len() <= 100
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

pub fn valid_login(login: &str) -> bool {
    !login.is_empty()
        && login.len() <= 39
        && !login.starts_with('-')
        && login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Validate a goal before it is stored. Returns a short reason on refusal.
pub fn check_goal(goal: &Goal) -> Result<(), &'static str> {
    if goal.name.trim().is_empty() || goal.name.chars().count() > MAX_NAME {
        return Err("invalid_name");
    }
    match &goal.source {
        Source::Milestone { repo, milestone } => {
            if !valid_repo(repo) {
                return Err("invalid_repo");
            }
            if milestone.trim().is_empty() || milestone.chars().count() > 255 {
                return Err("invalid_milestone");
            }
        }
        Source::Label { repo, label } => {
            if !valid_repo(repo) {
                return Err("invalid_repo");
            }
            if label.trim().is_empty() || label.chars().count() > 50 {
                return Err("invalid_label");
            }
        }
        Source::Repo { repo } => {
            if !valid_repo(repo) {
                return Err("invalid_repo");
            }
        }
        Source::Project { owner, number } => {
            if !valid_login(owner) || *number == 0 {
                return Err("invalid_project");
            }
        }
        Source::File { path } => {
            if !path.starts_with('/') || path.len() > 4096 || path.contains('\0') {
                return Err("invalid_path");
            }
        }
        Source::List { items } => {
            if items.len() > MAX_LIST_ITEMS
                || items
                    .iter()
                    .any(|i| i.text.trim().is_empty() || i.text.chars().count() > MAX_TEXT)
            {
                return Err("invalid_list");
            }
        }
    }
    Ok(())
}

/// A list kept in Pigeon needs no fetch: its lane is drawn from the goal.
pub fn list_lane(goal: &Goal) -> Option<Lane> {
    let Source::List { items } = &goal.source else {
        return None;
    };
    Some(Lane {
        goal: goal.id.clone(),
        name: goal.name.clone(),
        items: items
            .iter()
            .map(|i| Item {
                key: i.id.clone(),
                title: clean(&i.text, MAX_TEXT),
                state: i.state,
                url: None,
                number: None,
                assignees: vec![],
                updated_at: Some(i.updated_at),
                closed_at: (i.state == State::Done).then_some(i.updated_at),
                labels: vec![],
            })
            .collect(),
        error: None,
        prs_open: None,
    })
}

fn counts(items: &[Item]) -> (usize, usize, usize) {
    items.iter().fold((0, 0, 0), |(o, p, d), i| match i.state {
        State::Open => (o + 1, p, d),
        State::InProgress => (o, p + 1, d),
        State::Done => (o, p, d + 1),
    })
}

fn percent(done: usize, total: usize) -> u64 {
    (done * 100).checked_div(total).unwrap_or(0) as u64
}

/// Done, in progress and open per lane, and for the whole board.
pub fn progress(lanes: &[Lane]) -> Value {
    let (mut o, mut p, mut d) = (0, 0, 0);
    let rows: Vec<Value> = lanes
        .iter()
        .map(|lane| {
            let (open, doing, done) = counts(&lane.items);
            o += open;
            p += doing;
            d += done;
            let total = open + doing + done;
            json!({"goal":lane.goal,"name":lane.name,"open":open,"in_progress":doing,
                "done":done,"total":total,"percent":percent(done,total),"error":lane.error})
        })
        .collect();
    let total = o + p + d;
    json!({"lanes":rows,"overall":{"open":o,"in_progress":p,"done":d,"total":total,
        "percent":percent(d,total)}})
}

fn card(lane: &Lane, item: &Item) -> Value {
    json!({"lane":lane.name,"goal":lane.goal,"key":item.key,"title":item.title,
        "url":item.url,"number":item.number,"assignees":item.assignees,"updated_at":item.updated_at})
}

/// Three columns across every lane. Done shows the most recent first and is
/// capped so a long history does not bury open work.
pub fn kanban(lanes: &[Lane], cap: usize) -> Value {
    let mut cols: [Vec<(Option<u64>, Value)>; 3] = Default::default();
    for lane in lanes {
        for item in &lane.items {
            let i = match item.state {
                State::Open => 0,
                State::InProgress => 1,
                State::Done => 2,
            };
            let when = item.closed_at.or(item.updated_at);
            cols[i].push((when, card(lane, item)));
        }
    }
    let [open, doing, mut done] = cols;
    let total_done = done.len();
    done.sort_by_key(|d| std::cmp::Reverse(d.0));
    let take = |v: Vec<(Option<u64>, Value)>| -> Vec<Value> {
        v.into_iter().take(cap).map(|(_, c)| c).collect()
    };
    let (open_n, doing_n) = (open.len(), doing.len());
    json!({"columns":[
        {"state":"open","title":"Open","count":open_n,"items":take(open)},
        {"state":"in_progress","title":"In progress","count":doing_n,"items":take(doing)},
        {"state":"done","title":"Done","count":total_done,"items":take(done)},
    ]})
}

/// Most recently changed items across the board.
pub fn activity(lanes: &[Lane], limit: usize) -> Value {
    let mut rows: Vec<(u64, Value)> = lanes
        .iter()
        .flat_map(|lane| {
            lane.items.iter().filter_map(move |item| {
                let at = item.updated_at.max(item.closed_at)?;
                let event = match (item.state, item.closed_at) {
                    (State::Done, Some(c)) if c >= at.saturating_sub(5) => "done",
                    (State::InProgress, _) => "in_progress",
                    _ => "updated",
                };
                let mut v = card(lane, item);
                v["event"] = json!(event);
                v["at"] = json!(at);
                Some((at, v))
            })
        })
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.0));
    Value::Array(rows.into_iter().take(limit).map(|(_, v)| v).collect())
}

/// Parse an RFC 3339 time into Unix seconds.
pub fn unix(text: &str) -> Option<u64> {
    let t =
        time::OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339).ok()?;
    u64::try_from(t.unix_timestamp()).ok()
}
