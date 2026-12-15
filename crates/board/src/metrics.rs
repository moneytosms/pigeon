//! What a lane can show beyond progress (#76): items closed over time, an
//! estimated finish, open pull requests, blocked items and items gone quiet.
//! Every estimate is a range from what actually closed, never a promise.
use crate::{Item, Lane, State};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const DAY: u64 = 86_400;
/// The finish estimate uses what closed in this window.
pub const WINDOW_DAYS: u64 = 21;
/// Fewer closed items than this in the window gives no estimate.
pub const MIN_CLOSED: usize = 10;
/// An open item with no update for this long counts as quiet.
pub const QUIET_DAYS: u64 = 14;
const WEEKS: u64 = 6;
const SAMPLE: usize = 5;
/// No estimate is shown further out than this.
const HORIZON_DAYS: f64 = 730.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    Percent,
    Closed,
    Finish,
    Prs,
    Blocked,
    Quiet,
}

pub const ALL: [Metric; 6] = [
    Metric::Percent,
    Metric::Closed,
    Metric::Finish,
    Metric::Prs,
    Metric::Blocked,
    Metric::Quiet,
];
pub const DEFAULT: [Metric; 3] = [Metric::Percent, Metric::Finish, Metric::Blocked];

impl Metric {
    pub fn name(self) -> &'static str {
        match self {
            Metric::Percent => "percent",
            Metric::Closed => "closed",
            Metric::Finish => "finish",
            Metric::Prs => "prs",
            Metric::Blocked => "blocked",
            Metric::Quiet => "quiet",
        }
    }
}

/// `percent,finish,prs`, or `default`. Order is kept, repeats dropped.
pub fn parse(list: &str) -> Result<Vec<Metric>, &'static str> {
    if list.trim() == "default" {
        return Ok(vec![]);
    }
    let mut out = Vec::new();
    for word in list.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        let m = ALL
            .into_iter()
            .find(|m| m.name() == word)
            .ok_or("unknown_metric")?;
        if !out.contains(&m) {
            out.push(m);
        }
    }
    if out.is_empty() {
        return Err("unknown_metric");
    }
    Ok(out)
}

/// A size label's weight: `size: S` to `XL`, `size/m`, `points: 3`,
/// `estimate: 5`. Anything else has no size.
pub fn size(labels: &[String]) -> Option<f64> {
    labels.iter().find_map(|l| {
        let l = l.trim().to_ascii_lowercase();
        let (key, value) = l
            .split_once(':')
            .or_else(|| l.split_once('/'))
            .map(|(k, v)| (k.trim(), v.trim()))?;
        match key {
            "size" => match value {
                "xs" => Some(0.5),
                "s" | "small" => Some(1.0),
                "m" | "medium" => Some(2.0),
                "l" | "large" => Some(3.0),
                "xl" => Some(5.0),
                "xxl" => Some(8.0),
                v => v.parse::<f64>().ok(),
            },
            "points" | "estimate" | "sp" => value.parse::<f64>().ok(),
            _ => None,
        }
        .filter(|w| w.is_finite() && *w > 0.0 && *w <= 100.0)
    })
}

pub fn blocked(labels: &[String]) -> bool {
    labels.iter().any(|l| {
        let l = l.to_ascii_lowercase();
        l.contains("blocked") || l.contains("blocker") || l.contains("on hold") || l == "waiting"
    })
}

fn open(item: &Item) -> bool {
    item.state != State::Done
}

fn sample(items: &[&Item]) -> Vec<Value> {
    items
        .iter()
        .take(SAMPLE)
        .map(|i| json!({"key":i.key,"title":i.title,"url":i.url,"number":i.number,"updated_at":i.updated_at}))
        .collect()
}

/// Closed items per week, oldest first, ending with the current week.
fn closed_by_week(items: &[Item], now: u64) -> Vec<Value> {
    (0..WEEKS)
        .rev()
        .map(|back| {
            let end = now.saturating_sub(back * 7 * DAY);
            let start = end.saturating_sub(7 * DAY);
            let count = items
                .iter()
                .filter(|i| i.closed_at.is_some_and(|c| c > start && c <= end))
                .count();
            json!({"start":start,"count":count})
        })
        .collect()
}

/// Estimated finish as a range from the closing rate over the last three
/// weeks. The range widens when few items closed.
pub fn finish(items: &[Item], now: u64) -> Value {
    let sized = items.iter().any(|i| size(&i.labels).is_some());
    let weight = |i: &Item| {
        if sized {
            size(&i.labels).unwrap_or(1.0)
        } else {
            1.0
        }
    };
    let remaining: f64 = items.iter().filter(|i| open(i)).map(weight).sum();
    let since = now.saturating_sub(WINDOW_DAYS * DAY);
    let recent: Vec<&Item> = items
        .iter()
        .filter(|i| i.state == State::Done && i.closed_at.is_some_and(|c| c > since && c <= now))
        .collect();
    let closed: f64 = recent.iter().map(|i| weight(i)).sum();
    let base = json!({"closed_recent":recent.len(),"window_days":WINDOW_DAYS,
        "remaining":remaining,"sized":sized,"min_closed":MIN_CLOSED});
    let with = |status: &str, extra: Value| {
        let mut v = base.clone();
        v["status"] = json!(status);
        if let (Some(v), Some(extra)) = (v.as_object_mut(), extra.as_object()) {
            v.extend(extra.clone());
        }
        v
    };
    if items.is_empty() {
        return with("empty", json!({}));
    }
    if remaining <= 0.0 {
        return with("done", json!({}));
    }
    if recent.len() < MIN_CLOSED {
        return with("not_enough_history", json!({}));
    }
    let per_day = closed / WINDOW_DAYS as f64;
    // About one and a half standard deviations of a count of this size.
    let spread = 1.5 / (recent.len() as f64).sqrt();
    let fast = per_day * (1.0 + spread);
    let slow = per_day * (1.0 - spread).max(0.25);
    let days = |rate: f64| remaining / rate;
    let at = |d: f64| now + (d.min(HORIZON_DAYS) * DAY as f64) as u64;
    let (early, late) = (days(fast), days(slow));
    with(
        if late > HORIZON_DAYS {
            "beyond_horizon"
        } else {
            "range"
        },
        json!({"earliest":at(early),"latest":at(late),"per_week":per_day * 7.0}),
    )
}

/// Every metric for one lane. The caller picks which to show.
pub fn lane(lane: &Lane, now: u64) -> Value {
    let open_items: Vec<&Item> = lane.items.iter().filter(|i| open(i)).collect();
    let mut blocked_items: Vec<&Item> = open_items
        .iter()
        .copied()
        .filter(|i| blocked(&i.labels))
        .collect();
    blocked_items.sort_by_key(|i| i.updated_at.unwrap_or(0));
    let quiet_cut = now.saturating_sub(QUIET_DAYS * DAY);
    let mut quiet: Vec<&Item> = open_items
        .iter()
        .copied()
        .filter(|i| i.updated_at.is_some_and(|u| u < quiet_cut))
        .collect();
    quiet.sort_by_key(|i| i.updated_at.unwrap_or(0));
    json!({
        "closed": closed_by_week(&lane.items, now),
        "finish": finish(&lane.items, now),
        "prs": lane.prs_open,
        "blocked": {"count":blocked_items.len(),"items":sample(&blocked_items)},
        "quiet": {"count":quiet.len(),"days":QUIET_DAYS,"items":sample(&quiet)},
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(n: u64, state: State, closed: Option<u64>, labels: &[&str]) -> Item {
        Item {
            key: format!("#{n}"),
            title: format!("Item {n}"),
            state,
            url: None,
            number: Some(n),
            assignees: vec![],
            updated_at: Some(closed.unwrap_or(1_000)),
            closed_at: closed,
            labels: labels.iter().map(|s| s.to_string()).collect(),
        }
    }

    const NOW: u64 = 1_800_000_000;

    #[test]
    fn parses_lists_and_sizes() {
        assert_eq!(
            parse("finish, prs,finish").unwrap(),
            [Metric::Finish, Metric::Prs]
        );
        assert!(parse("default").unwrap().is_empty());
        assert!(parse("speed").is_err());
        assert!(parse(",").is_err());
        assert_eq!(size(&["Size: L".into()]), Some(3.0));
        assert_eq!(size(&["points: 5".into()]), Some(5.0));
        assert_eq!(size(&["size/xl".into()]), Some(5.0));
        assert_eq!(size(&["bug".into(), "points: -1".into()]), None);
        assert!(blocked(&["Blocked by #12".into()]));
        assert!(!blocked(&["bug".into()]));
    }

    #[test]
    fn finish_needs_history_and_gives_a_range() {
        let mut items: Vec<Item> = (0..9)
            .map(|n| item(n, State::Done, Some(NOW - (n + 1) * DAY), &[]))
            .collect();
        items.extend((100..120).map(|n| item(n, State::Open, None, &[])));
        assert_eq!(finish(&items, NOW)["status"], "not_enough_history");
        // 21 closed in 21 days is 1 a day; 20 left is about 20 days.
        items.extend((9..21).map(|n| item(n, State::Done, Some(NOW - (n % 20 + 1) * DAY), &[])));
        let f = finish(&items, NOW);
        assert_eq!(f["status"], "range");
        let early = (f["earliest"].as_u64().unwrap() - NOW) / DAY;
        let late = (f["latest"].as_u64().unwrap() - NOW) / DAY;
        assert!(early < 20 && late > 20, "{early} {late}");
        assert!((f["per_week"].as_f64().unwrap() - 7.0).abs() < 0.01);
        let done: Vec<Item> = vec![item(1, State::Done, Some(NOW - DAY), &[])];
        assert_eq!(finish(&done, NOW)["status"], "done");
        // Closed items older than the window count for nothing.
        let old: Vec<Item> = (0..30)
            .map(|n| item(n, State::Done, Some(NOW - 40 * DAY), &[]))
            .chain([item(99, State::Open, None, &[])])
            .collect();
        assert_eq!(finish(&old, NOW)["status"], "not_enough_history");
    }

    #[test]
    fn sizes_weigh_remaining_work() {
        let mut items: Vec<Item> = (0..12)
            .map(|n| item(n, State::Done, Some(NOW - DAY), &["size: s"]))
            .collect();
        items.push(item(50, State::Open, None, &["size: xl"]));
        items.push(item(51, State::Open, None, &[]));
        let f = finish(&items, NOW);
        assert_eq!(f["sized"], true);
        assert_eq!(f["remaining"], 6.0);
    }

    #[test]
    fn blocked_and_quiet_items() {
        let lane = Lane {
            goal: "g".into(),
            name: "L".into(),
            items: vec![
                item(1, State::Open, None, &["blocked"]),
                Item {
                    updated_at: Some(NOW - DAY),
                    ..item(2, State::InProgress, None, &[])
                },
                item(3, State::Done, Some(NOW - DAY), &["blocked"]),
            ],
            error: None,
            prs_open: Some(2),
        };
        let m = super::lane(&lane, NOW);
        assert_eq!(m["blocked"]["count"], 1);
        assert_eq!(m["quiet"]["count"], 1);
        assert_eq!(m["quiet"]["items"][0]["key"], "#1");
        assert_eq!(m["prs"], 2);
        assert_eq!(m["closed"].as_array().unwrap().len(), 6);
        assert_eq!(m["closed"][5]["count"], 1);
    }
}
