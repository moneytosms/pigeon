use crate::{Limit, Provider, Record, Tokens, price};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

const DAY: u64 = 86_400;
const BLOCK: u64 = 5 * 3600;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub now: u64,
    /// Seconds east of UTC, for day and hour labels.
    pub offset: i64,
    pub days: u32,
    /// Raise a limit alert at or above this percent.
    pub limit_alert: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Totals {
    pub calls: u64,
    pub tokens: Tokens,
    /// Estimated USD for calls with a known price.
    pub cost: f64,
    /// Tokens from models without a price (Codex, unknown models).
    pub unpriced: u64,
}

impl Totals {
    fn add(&mut self, r: &Record) {
        self.calls += 1;
        self.tokens.add(&r.tokens);
        match price::cost(&r.model, &r.tokens, r.fast) {
            Some(usd) => self.cost += usd,
            None => self.unpriced += r.tokens.total(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Bucket {
    pub label: String,
    pub start: u64,
    #[serde(flatten)]
    pub totals: Totals,
}

#[derive(Debug, Serialize)]
pub struct ModelRow {
    pub provider: Provider,
    pub model: String,
    pub priced: bool,
    #[serde(flatten)]
    pub totals: Totals,
}

#[derive(Debug, Serialize)]
pub struct Block {
    pub start: u64,
    pub end: u64,
    pub active: bool,
    pub cost_per_hour: f64,
    pub projected_cost: f64,
    #[serde(flatten)]
    pub totals: Totals,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct LimitView {
    pub provider: Provider,
    pub window_minutes: u64,
    pub used_percent: f64,
    pub resets_at: u64,
    pub seen_at: u64,
    /// Share of the window that has passed, in percent.
    pub elapsed_percent: f64,
    /// "ahead" (using faster than time passes), "on" or "under"; "reset" once
    /// the window has ended since the last report.
    pub pace: &'static str,
}

#[derive(Debug, Serialize)]
pub struct SessionView {
    pub provider: Provider,
    pub session: String,
    pub model: String,
    pub last: u64,
    pub context: u64,
    pub window: Option<u64>,
    pub fill_percent: Option<f64>,
    #[serde(flatten)]
    pub totals: Totals,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Alert {
    Limit {
        provider: Provider,
        window_minutes: u64,
        used_percent: f64,
        resets_at: u64,
    },
    CostSpike {
        today: f64,
        baseline: f64,
    },
    Context {
        provider: Provider,
        session: String,
        fill_percent: f64,
    },
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub today: Totals,
    pub week: Totals,
    pub days: Vec<Bucket>,
    pub hours: Vec<Bucket>,
    pub models: Vec<ModelRow>,
    pub block: Option<Block>,
    pub limits: Vec<LimitView>,
    pub sessions: Vec<SessionView>,
    pub alerts: Vec<Alert>,
}

fn local(at: u64, offset: i64) -> i64 {
    at as i64 + offset
}

pub fn day_label(day: i64) -> String {
    let date = time::OffsetDateTime::from_unix_timestamp(day * DAY as i64)
        .map(|t| t.date())
        .unwrap_or(time::Date::MIN);
    format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        u8::from(date.month()),
        date.day()
    )
}

/// Drops repeated Claude messages (the same message id and request id in
/// several transcripts after a resume), keeping the first.
pub fn dedupe(records: &mut Vec<Record>) {
    let mut seen = HashSet::new();
    records.retain(|r| r.key.is_none_or(|k| seen.insert(k)));
}

pub fn pace(l: &Limit, now: u64) -> LimitView {
    let window = l.window_minutes.max(1) * 60;
    let (elapsed, pace) = if l.resets_at == 0 {
        (0.0, "on")
    } else if l.resets_at <= now {
        (100.0, "reset")
    } else {
        let left = (l.resets_at - now).min(window);
        let e = (window - left) as f64 * 100.0 / window as f64;
        let label = if l.used_percent > e + 10.0 {
            "ahead"
        } else if l.used_percent + 10.0 < e {
            "under"
        } else {
            "on"
        };
        (e, label)
    };
    LimitView {
        provider: l.provider,
        window_minutes: l.window_minutes,
        used_percent: l.used_percent,
        resets_at: l.resets_at,
        seen_at: l.seen_at,
        elapsed_percent: (elapsed * 10.0).round() / 10.0,
        pace,
    }
}

/// Claude Code's 5-hour blocks, as ccusage draws them: a block starts at the
/// hour of the first call after a 5-hour gap and lasts 5 hours.
fn current_block(records: &[&Record], now: u64) -> Option<Block> {
    let mut claude: Vec<&&Record> = records
        .iter()
        .filter(|r| r.provider == Provider::Claude)
        .collect();
    claude.sort_by_key(|r| r.at);
    let mut start: Option<u64> = None;
    let mut last = 0;
    let mut totals = Totals::default();
    for r in claude {
        let new = match start {
            None => true,
            Some(s) => r.at >= s + BLOCK || r.at.saturating_sub(last) >= BLOCK,
        };
        if new {
            start = Some(r.at / 3600 * 3600);
            totals = Totals::default();
        }
        totals.add(r);
        last = r.at;
    }
    let start = start?;
    let end = start + BLOCK;
    let active = now < end && now.saturating_sub(last) < BLOCK;
    let hours = (last.max(start + 60) - start) as f64 / 3600.0;
    let cost_per_hour = totals.cost / hours;
    Some(Block {
        start,
        end,
        active,
        cost_per_hour,
        projected_cost: if active {
            totals.cost + cost_per_hour * (end.saturating_sub(now) as f64 / 3600.0)
        } else {
            totals.cost
        },
        totals,
    })
}

pub fn build(records: &[Record], limits: &[Limit], o: Options) -> Report {
    let days = o.days.clamp(1, 31) as i64;
    let today = local(o.now, o.offset).div_euclid(DAY as i64);
    let first_day = today - days + 1;
    let this_hour = local(o.now, o.offset).div_euclid(3600);
    let in_range: Vec<&Record> = records
        .iter()
        .filter(|r| {
            local(r.at, o.offset).div_euclid(DAY as i64) >= first_day && r.at <= o.now + 300
        })
        .collect();

    let mut by_day: BTreeMap<i64, Totals> = (first_day..=today)
        .map(|d| (d, Totals::default()))
        .collect();
    let mut by_hour: BTreeMap<i64, Totals> = (this_hour - 23..=this_hour)
        .map(|h| (h, Totals::default()))
        .collect();
    let mut by_model: HashMap<(Provider, String), Totals> = HashMap::new();
    let mut week = Totals::default();
    let mut sessions: HashMap<(Provider, String), (Totals, &Record)> = HashMap::new();
    for r in &in_range {
        let l = local(r.at, o.offset);
        if let Some(t) = by_day.get_mut(&l.div_euclid(DAY as i64)) {
            t.add(r);
        }
        if let Some(t) = by_hour.get_mut(&l.div_euclid(3600)) {
            t.add(r);
        }
        if l.div_euclid(DAY as i64) > today - 7 {
            week.add(r);
        }
        by_model
            .entry((r.provider, crate::price::normalize(&r.model)))
            .or_default()
            .add(r);
        if !r.session.is_empty() {
            let e = sessions
                .entry((r.provider, r.session.clone()))
                .or_insert_with(|| (Totals::default(), r));
            e.0.add(r);
            if r.at >= e.1.at {
                e.1 = r;
            }
        }
    }

    let mut models: Vec<ModelRow> = by_model
        .into_iter()
        .map(|((provider, model), totals)| ModelRow {
            priced: price::lookup(&model, 0).is_some(),
            provider,
            model,
            totals,
        })
        .collect();
    models.sort_by(|a, b| {
        b.totals
            .cost
            .total_cmp(&a.totals.cost)
            .then(b.totals.tokens.total().cmp(&a.totals.tokens.total()))
    });

    let mut sessions: Vec<SessionView> = sessions
        .into_iter()
        .map(|((provider, session), (totals, last))| {
            let window = last.window;
            SessionView {
                provider,
                session,
                model: last.model.clone(),
                last: last.at,
                context: last.context,
                fill_percent: window
                    .filter(|w| *w > 0)
                    .map(|w| ((last.context as f64 * 1000.0 / w as f64).round() / 10.0).min(100.0)),
                window,
                totals,
            }
        })
        .collect();
    sessions.sort_by_key(|s| std::cmp::Reverse(s.last));
    sessions.truncate(8);

    // Latest report per provider and window length.
    let mut latest: BTreeMap<(Provider, u64), &Limit> = BTreeMap::new();
    for l in limits {
        let e = latest.entry((l.provider, l.window_minutes)).or_insert(l);
        if l.seen_at >= e.seen_at {
            *e = l;
        }
    }
    let limits: Vec<LimitView> = latest.values().map(|l| pace(l, o.now)).collect();

    let day_totals: Vec<&Totals> = by_day.values().collect();
    let today_totals = by_day.get(&today).cloned().unwrap_or_default();
    let mut alerts = Vec::new();
    for l in &limits {
        if l.pace != "reset" && l.used_percent >= o.limit_alert {
            alerts.push(Alert::Limit {
                provider: l.provider,
                window_minutes: l.window_minutes,
                used_percent: l.used_percent,
                resets_at: l.resets_at,
            });
        }
    }
    let prior: Vec<f64> = day_totals
        .iter()
        .rev()
        .skip(1)
        .take(7)
        .map(|t| t.cost)
        .collect();
    let baseline = if prior.is_empty() {
        0.0
    } else {
        prior.iter().sum::<f64>() / prior.len() as f64
    };
    if baseline > 0.0 && today_totals.cost >= 1.0 && today_totals.cost > baseline * 2.0 {
        alerts.push(Alert::CostSpike {
            today: today_totals.cost,
            baseline,
        });
    }
    for s in &sessions {
        if let Some(fill) = s.fill_percent
            && fill >= 85.0
            && o.now.saturating_sub(s.last) < 3600
        {
            alerts.push(Alert::Context {
                provider: s.provider,
                session: s.session.clone(),
                fill_percent: fill,
            });
        }
    }

    Report {
        today: today_totals,
        week,
        block: current_block(&in_range, o.now),
        days: by_day
            .into_iter()
            .map(|(d, totals)| Bucket {
                label: day_label(d),
                start: (d * DAY as i64 - o.offset).max(0) as u64,
                totals,
            })
            .collect(),
        hours: by_hour
            .into_iter()
            .map(|(h, totals)| Bucket {
                label: format!("{:02}:00", h.rem_euclid(24)),
                start: (h * 3600 - o.offset).max(0) as u64,
                totals,
            })
            .collect(),
        models,
        limits,
        sessions,
        alerts,
    }
}
