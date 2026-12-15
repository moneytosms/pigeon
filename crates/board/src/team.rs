//! Team board (#78): what one owner shares with a room about their board,
//! and how a member's app combines what teammates shared. Pure data: the
//! daemon owns the share rules, approvals and the room.
//!
//! Only goals the owner picked for that room leave the machine, at the level
//! the owner picked. Written summaries are separate and need approval.
use crate::{Goal, Lane, State, clean, metrics};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Fits one room message (4096 bytes) with room to spare.
pub const MAX_ENCODED: usize = 3800;
pub const MAX_SHARED_GOALS: usize = 10;
pub const MAX_ITEMS_PER_GOAL: usize = 20;
pub const MAX_SUMMARY: usize = 280;
const MAX_TITLE: usize = 80;
const MAX_GOAL_NAME: usize = 60;
/// An update older than this is shown as stale, with its age.
pub const STALE_SECS: u64 = 3600;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Nothing leaves the machine.
    #[default]
    Off,
    /// Goal names and counts.
    Counts,
    /// Counts plus item titles and their states.
    Items,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SummaryMode {
    /// Written summaries are never shared.
    #[default]
    Never,
    /// Each written summary waits for the owner's approval.
    Ask,
    /// The owner allows written summaries in this room.
    Allow,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Share {
    #[serde(default)]
    pub level: Level,
    /// Goal ids the owner picked for this room. Nothing else is shared.
    #[serde(default)]
    pub goals: Vec<String>,
    #[serde(default)]
    pub summary: SummaryMode,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharedItem {
    pub t: String,
    /// `o` open, `p` in progress, `d` done.
    pub s: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharedGoal {
    pub name: String,
    pub total: u32,
    pub done: u32,
    pub doing: u32,
    pub blocked: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<SharedItem>,
    /// Items left out to fit the message.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub more: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Update {
    pub v: u8,
    pub at: u64,
    pub goals: Vec<SharedGoal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

fn code(state: State) -> &'static str {
    match state {
        State::Open => "o",
        State::InProgress => "p",
        State::Done => "d",
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The update this owner would share in a room, or `None` when sharing is
/// off or no picked goal exists. `summary` is already approved.
pub fn build(
    goals: &[Goal],
    lanes: &[Lane],
    share: &Share,
    summary: Option<&str>,
    at: u64,
) -> Option<Update> {
    if share.level == Level::Off {
        return None;
    }
    let mut shared = Vec::new();
    for goal in goals
        .iter()
        .filter(|g| share.goals.contains(&g.id))
        .take(MAX_SHARED_GOALS)
    {
        let items: Vec<_> = lanes
            .iter()
            .filter(|l| l.goal == goal.id && l.error.is_none())
            .flat_map(|l| l.items.iter())
            .collect();
        let of = |s: State| count(items.iter().filter(|i| i.state == s).count());
        let mut open: Vec<_> = items.iter().filter(|i| i.state != State::Done).collect();
        open.sort_by_key(|i| {
            (
                i.state != State::InProgress,
                std::cmp::Reverse(i.updated_at),
            )
        });
        let listed: Vec<SharedItem> = if share.level == Level::Items {
            open.iter()
                .take(MAX_ITEMS_PER_GOAL)
                .map(|i| SharedItem {
                    t: clean(&i.title, MAX_TITLE),
                    s: code(i.state).into(),
                })
                .collect()
        } else {
            vec![]
        };
        let more = if share.level == Level::Items {
            count(open.len().saturating_sub(listed.len()))
        } else {
            0
        };
        shared.push(SharedGoal {
            name: clean(&goal.name, MAX_GOAL_NAME),
            total: count(items.len()),
            done: of(State::Done),
            doing: of(State::InProgress),
            blocked: count(
                items
                    .iter()
                    .filter(|i| i.state != State::Done && metrics::blocked(&i.labels))
                    .count(),
            ),
            items: listed,
            more,
        });
    }
    if shared.is_empty() {
        return None;
    }
    let summary = match share.summary {
        SummaryMode::Never => None,
        _ => summary
            .filter(|s| !s.trim().is_empty())
            .map(|s| clean(s, MAX_SUMMARY)),
    };
    Some(Update {
        v: 1,
        at,
        goals: shared,
        summary,
    })
}

/// One line of JSON that fits a room message. Item titles are dropped from
/// the end until it fits; counts always stay.
pub fn encode(update: &Update) -> Option<String> {
    let mut u = update.clone();
    loop {
        let text = serde_json::to_string(&u).ok()?;
        if text.len() <= MAX_ENCODED {
            return Some(text);
        }
        let longest = u
            .goals
            .iter_mut()
            .filter(|g| !g.items.is_empty())
            .max_by_key(|g| g.items.len())?;
        longest.items.pop();
        longest.more = longest.more.saturating_add(1);
    }
}

/// Reads a teammate's update. Anything outside the format is refused.
/// What a room gets when its owner stops sharing: nothing but the time.
pub fn withdrawn(at: u64) -> String {
    format!(r#"{{"v":1,"at":{at},"goals":[]}}"#)
}

/// Whether two encoded updates say the same thing, ignoring when they
/// were built. Used to post only when something changed.
pub fn same_content(a: &str, b: &str) -> bool {
    let strip = |t: &str| {
        serde_json::from_str::<Update>(t).ok().map(|mut u| {
            u.at = 0;
            u
        })
    };
    matches!((strip(a), strip(b)), (Some(x), Some(y)) if x == y)
}

pub fn decode(text: &str) -> Result<Update, &'static str> {
    if text.len() > MAX_ENCODED || text.contains('\n') {
        return Err("invalid_update");
    }
    let u: Update = serde_json::from_str(text).map_err(|_| "invalid_update")?;
    // No goals and no summary means the sender stopped sharing.
    let fits = u.v == 1
        && u.at > 0
        && (!u.goals.is_empty() || u.summary.is_none())
        && u.goals.len() <= MAX_SHARED_GOALS
        && u.summary
            .as_ref()
            .is_none_or(|s| !s.trim().is_empty() && s.chars().count() <= MAX_SUMMARY + 1)
        && u.goals.iter().all(|g| {
            !g.name.trim().is_empty()
                && g.name.chars().count() <= MAX_GOAL_NAME + 1
                && g.done <= g.total
                && g.doing <= g.total
                && g.blocked <= g.total
                && g.items.len() <= MAX_ITEMS_PER_GOAL
                && g.items.iter().all(|i| {
                    matches!(i.s.as_str(), "o" | "p" | "d")
                        && !i.t.trim().is_empty()
                        && i.t.chars().count() <= MAX_TITLE + 1
                })
        });
    if !fits {
        return Err("invalid_update");
    }
    // Shown as plain text; strip anything a terminal or page could act on.
    Ok(Update {
        summary: u.summary.map(|s| clean(&s, MAX_SUMMARY)),
        goals: u
            .goals
            .into_iter()
            .map(|g| SharedGoal {
                name: clean(&g.name, MAX_GOAL_NAME),
                items: g
                    .items
                    .into_iter()
                    .map(|i| SharedItem {
                        t: clean(&i.t, MAX_TITLE),
                        s: i.s,
                    })
                    .collect(),
                ..g
            })
            .collect(),
        ..u
    })
}

/// A teammate's latest update as their app received it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Received {
    pub member: String,
    pub name: String,
    pub received_at: u64,
    pub update: Update,
}

/// Keeps only each member's newest update.
pub fn keep_newest(all: &mut Vec<Received>, new: Received) -> bool {
    if let Some(old) = all.iter_mut().find(|r| r.member == new.member) {
        if new.update.at <= old.update.at {
            return false;
        }
        *old = new;
    } else {
        all.push(new);
    }
    true
}

/// The room's combined board: one card per teammate, newest first, each
/// with its age and a stale flag, plus totals across fresh updates.
pub fn combine(received: &[Received], now: u64) -> Value {
    // A withdrawn update hides that teammate.
    let mut rows: Vec<&Received> = received
        .iter()
        .filter(|r| !r.update.goals.is_empty() || r.update.summary.is_some())
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.update.at));
    let (mut total, mut done, mut doing, mut blocked) = (0_u64, 0_u64, 0_u64, 0_u64);
    let people: Vec<Value> = rows
        .iter()
        .map(|r| {
            // A sender's clock can run ahead, so age from whichever is older.
            let age = now.saturating_sub(r.update.at.min(r.received_at));
            let stale = age > STALE_SECS;
            if !stale {
                for g in &r.update.goals {
                    total += u64::from(g.total);
                    done += u64::from(g.done);
                    doing += u64::from(g.doing);
                    blocked += u64::from(g.blocked);
                }
            }
            json!({
                "member": r.member,
                "name": r.name,
                "at": r.update.at,
                "age_secs": age,
                "stale": stale,
                "goals": r.update.goals,
                "summary": r.update.summary,
            })
        })
        .collect();
    json!({
        "people": people,
        "totals": {"total": total, "done": done, "doing": doing, "blocked": blocked},
        "stale_after": STALE_SECS,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Item, Source};

    fn item(n: u32, state: State, labels: &[&str]) -> Item {
        Item {
            key: format!("k{n}"),
            title: format!("Task {n}"),
            state,
            url: Some("https://github.com/a/b/issues/1".into()),
            number: Some(u64::from(n)),
            assignees: vec!["someone".into()],
            updated_at: Some(u64::from(n)),
            closed_at: None,
            labels: labels.iter().map(|l| l.to_string()).collect(),
        }
    }

    fn board() -> (Vec<Goal>, Vec<Lane>) {
        let goal = |id: &str, name: &str| Goal {
            id: id.into(),
            name: name.into(),
            source: Source::List { items: vec![] },
            metrics: vec![],
            guess: None,
        };
        let goals = vec![goal("g1", "Launch"), goal("g2", "Private client work")];
        let lanes = vec![
            Lane {
                goal: "g1".into(),
                name: "Launch".into(),
                items: vec![
                    item(1, State::Done, &[]),
                    item(2, State::InProgress, &[]),
                    item(3, State::Open, &["blocked"]),
                ],
                error: None,
                prs_open: None,
            },
            Lane {
                goal: "g2".into(),
                name: "Secret".into(),
                items: vec![item(9, State::Open, &[])],
                error: None,
                prs_open: None,
            },
        ];
        (goals, lanes)
    }

    #[test]
    fn shares_only_picked_goals_at_the_picked_level() {
        let (goals, lanes) = board();
        let mut share = Share::default();
        assert_eq!(build(&goals, &lanes, &share, None, 5), None);
        share.level = Level::Counts;
        assert_eq!(build(&goals, &lanes, &share, None, 5), None);
        share.goals = vec!["g1".into()];
        let u = build(&goals, &lanes, &share, Some("Shipping Friday"), 5).unwrap();
        assert_eq!(u.goals.len(), 1);
        assert_eq!(
            (
                u.goals[0].total,
                u.goals[0].done,
                u.goals[0].doing,
                u.goals[0].blocked
            ),
            (3, 1, 1, 1)
        );
        assert!(u.goals[0].items.is_empty());
        assert_eq!(u.summary, None, "summaries are off unless allowed");
        let text = encode(&u).unwrap();
        assert!(
            !text.contains("Private") && !text.contains("github.com") && !text.contains("someone")
        );
        share.level = Level::Items;
        share.summary = SummaryMode::Allow;
        let u = build(&goals, &lanes, &share, Some("Shipping Friday"), 5).unwrap();
        assert_eq!(
            u.goals[0].items[0],
            SharedItem {
                t: "Task 2".into(),
                s: "p".into()
            }
        );
        assert_eq!(
            u.goals[0].items.len(),
            2,
            "done items are counted, not listed"
        );
        assert_eq!(u.summary.as_deref(), Some("Shipping Friday"));
        assert_eq!(decode(&encode(&u).unwrap()).unwrap(), u);
    }

    #[test]
    fn big_updates_drop_titles_not_counts() {
        let (goals, _) = board();
        let lanes = vec![Lane {
            goal: "g1".into(),
            name: "Launch".into(),
            items: (0..500)
                .map(|n| Item {
                    title: "x".repeat(200),
                    ..item(n, State::Open, &[])
                })
                .collect(),
            error: None,
            prs_open: None,
        }];
        let share = Share {
            level: Level::Items,
            goals: vec!["g1".into()],
            summary: SummaryMode::Never,
        };
        let u = build(&goals, &lanes, &share, None, 5).unwrap();
        let text = encode(&u).unwrap();
        assert!(text.len() <= MAX_ENCODED);
        let back = decode(&text).unwrap();
        assert_eq!(back.goals[0].total, 500);
        assert_eq!(back.goals[0].items.len() as u32 + back.goals[0].more, 500);
    }

    #[test]
    fn decode_is_strict() {
        for bad in [
            "",
            "not json",
            r#"{"v":2,"at":1,"goals":[{"name":"a","total":1,"done":0,"doing":0,"blocked":0}]}"#,
            r#"{"v":1,"at":1,"goals":[],"summary":"x"}"#,
            r#"{"v":1,"at":1,"goals":[{"name":"a","total":1,"done":2,"doing":0,"blocked":0}]}"#,
            r#"{"v":1,"at":1,"goals":[{"name":"a","total":1,"done":0,"doing":0,"blocked":0,"items":[{"t":"x","s":"z"}]}]}"#,
            r#"{"v":1,"at":1,"goals":[{"name":"a","total":1,"done":0,"doing":0,"blocked":0}],"html":"<b>"}"#,
        ] {
            assert_eq!(decode(bad), Err("invalid_update"), "{bad}");
        }
        let u = decode(
            "{\"v\":1,\"at\":1,\"goals\":[{\"name\":\"a\\u202eb\",\"total\":1,\"done\":0,\"doing\":0,\"blocked\":0}]}",
        )
        .unwrap();
        assert!(!u.goals[0].name.contains('\u{202e}'));
    }

    #[test]
    fn combines_newest_per_member_and_marks_stale() {
        let up = |at: u64, total: u32| Update {
            v: 1,
            at,
            goals: vec![SharedGoal {
                name: "G".into(),
                total,
                done: 1,
                doing: 0,
                blocked: 0,
                items: vec![],
                more: 0,
            }],
            summary: None,
        };
        let r = |m: &str, at: u64, total: u32| Received {
            member: m.into(),
            name: m.to_uppercase(),
            received_at: at,
            update: up(at, total),
        };
        let mut all = vec![];
        assert!(keep_newest(&mut all, r("a", 100, 4)));
        assert!(
            !keep_newest(&mut all, r("a", 50, 9)),
            "older update ignored"
        );
        assert!(keep_newest(&mut all, r("a", 200, 5)));
        assert!(keep_newest(&mut all, r("b", 10, 7)));
        let v = combine(&all, 200 + STALE_SECS);
        assert_eq!(v["people"][0]["member"], "a");
        assert_eq!(v["people"][0]["stale"], false);
        assert_eq!(v["people"][1]["stale"], true);
        assert_eq!(
            v["totals"]["total"], 5,
            "stale updates are left out of totals"
        );
    }

    #[test]
    fn withdrawn_updates_hide_a_teammate_and_time_alone_is_no_change() {
        let gone = withdrawn(20);
        let u = decode(&gone).unwrap();
        assert!(u.goals.is_empty() && u.summary.is_none());
        // Empty goals with a summary is not a withdrawal and is refused.
        assert!(decode(r#"{"v":1,"at":5,"goals":[],"summary":"hi"}"#).is_err());
        let one =
            r#"{"v":1,"at":10,"goals":[{"name":"G","total":2,"done":1,"doing":0,"blocked":0}]}"#;
        let later = one.replace("\"at\":10", "\"at\":99");
        assert!(same_content(one, &later));
        assert!(!same_content(one, &gone));
        assert!(!same_content(one, "not json"));
        let rows = vec![
            Received {
                member: "a".into(),
                name: "Ada".into(),
                received_at: 30,
                update: decode(one).unwrap(),
            },
            Received {
                member: "b".into(),
                name: "Ivy".into(),
                received_at: 30,
                update: u,
            },
        ];
        let v = combine(&rows, 30);
        assert_eq!(v["people"].as_array().unwrap().len(), 1);
        assert_eq!(v["people"][0]["name"], "Ada");
    }
}
