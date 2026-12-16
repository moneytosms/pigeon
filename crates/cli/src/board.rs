//! `pigeon board`: the owner's roadmap board in the terminal.
use super::commands::{Fail, clean, ensure, resolve_room};
use pigeon_daemon::ipc;
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

pub const HELP: &str = r#"pigeon board [progress|kanban|lanes|activity|metrics]
pigeon board refresh                     Check GitHub and the roadmap file now
pigeon board add milestone OWNER/REPO TITLE [--name NAME]
pigeon board add label OWNER/REPO LABEL [--name NAME]
pigeon board add repo OWNER/REPO [--name NAME]
pigeon board add project OWNER NUMBER [--name NAME]   GitHub Projects board
pigeon board add file PATH [--name NAME]              Markdown checklist
pigeon board add list NAME                            A list kept in Pigeon
pigeon board item GOAL TEXT              Add to a Pigeon list
pigeon board check GOAL ITEM open|doing|done|delete
pigeon board remove GOAL
pigeon board metrics GOAL LIST           What a lane shows: percent, closed, finish,
                                         prs, blocked, quiet (comma list) or default
pigeon board guess GOAL TEXT             Your own finish guess, shown apart; "" clears
pigeon board agent                       The board your agent designs (off by default)
pigeon board agent on PROVIDER [--every MINUTES] [--yes]
                                         Redesign on a schedule: 20, 30, 60, 120, 240
                                         or 480 minutes. Shows the run count first
pigeon board agent off                   Stop the schedule
pigeon board agent describe TEXT         What you want the board to show
pigeon board agent run [PROVIDER] [--force]
                                         Redesign now; --force even if nothing changed.
                                         PROVIDER is saved first; the schedule stays
pigeon board agent unattended on|off [--yes]
                                         Let timed runs go without you. Also needs
                                         pigeon autonomy provider PROVIDER on
pigeon board team ROOM                   What you share with a room, and what it shares
pigeon board team ROOM share off|counts|items [--goals LIST] [--summary never|ask|allow]
                                         Nothing is shared until you pick goals
pigeon board team ROOM summary TEXT      Your own line for the room; "" clears
pigeon board team ROOM approve|decline   Your agent's proposed summary

GOAL is a goal's number, id or name. ITEM is an item's number or id.
GitHub goals use your signed-in gh CLI, read only. An estimated finish is a
range from what closed in the last 3 weeks, and needs 10 closed items. Size
labels (size: S to XL, points: N) count bigger issues for more."#;

#[derive(Debug, PartialEq)]
pub enum Board {
    Help,
    Show {
        view: &'static str,
        refresh: bool,
    },
    Add(Value),
    Item {
        goal: String,
        text: String,
    },
    Check {
        goal: String,
        item: String,
        state: &'static str,
    },
    Remove(String),
    Metrics {
        goal: String,
        list: String,
    },
    Guess {
        goal: String,
        text: String,
    },
    Agent(Agent),
    Team {
        room: String,
        action: Team,
    },
}

#[derive(Debug, PartialEq)]
pub enum Team {
    Show,
    Share {
        level: &'static str,
        goals: Option<String>,
        summary: Option<&'static str>,
    },
    Summary(String),
    Review(&'static str),
}

fn parse_team(args: &[String]) -> Result<Board, &'static str> {
    let mut words = Vec::new();
    let (mut goals, mut summary) = (None, None);
    let mut iter = args.iter().map(String::as_str);
    while let Some(arg) = iter.next() {
        match arg {
            "--" => {
                words.extend(iter);
                break;
            }
            "--help" | "-h" => return Ok(Board::Help),
            "--goals" if goals.is_none() => {
                goals = Some(iter.next().ok_or("--goals needs a comma list")?.to_string());
            }
            "--summary" if summary.is_none() => {
                summary = Some(match iter.next() {
                    Some("never") => "never",
                    Some("ask") => "ask",
                    Some("allow") => "allow",
                    _ => return Err("--summary must be never, ask or allow"),
                });
            }
            x if x.starts_with('-') => return Err("unknown option; use -- before literal text"),
            x => words.push(x),
        }
    }
    let (room, rest) = words.split_first().ok_or("which room? see pigeon rooms")?;
    let action = match rest {
        [] => Team::Show,
        ["share", level] => Team::Share {
            level: match *level {
                "off" => "off",
                "counts" => "counts",
                "items" => "items",
                _ => return Err("share level must be off, counts or items"),
            },
            goals: goals.take(),
            summary: summary.take(),
        },
        ["summary", text] => Team::Summary(text.to_string()),
        ["approve"] => Team::Review("approve"),
        ["decline"] => Team::Review("decline"),
        _ => return Err("invalid board team command; see pigeon board --help"),
    };
    if goals.is_some() || summary.is_some() {
        return Err("--goals and --summary go with share");
    }
    Ok(Board::Team {
        room: room.to_string(),
        action,
    })
}

#[derive(Debug, PartialEq)]
pub enum Agent {
    Show,
    On {
        provider: String,
        every: Option<u64>,
        yes: bool,
    },
    Off,
    Describe(String),
    Run {
        provider: Option<String>,
        force: bool,
    },
    Unattended {
        on: bool,
        yes: bool,
    },
}

fn parse_agent(args: &[String]) -> Result<Board, &'static str> {
    let mut words = Vec::new();
    let mut every = None;
    let (mut yes, mut force) = (false, false);
    let mut iter = args.iter().map(String::as_str);
    while let Some(arg) = iter.next() {
        match arg {
            "--" => {
                words.extend(iter);
                break;
            }
            "--help" | "-h" => return Ok(Board::Help),
            "--every" if every.is_none() => {
                every = Some(
                    iter.next()
                        .and_then(|v| v.parse::<u64>().ok())
                        .filter(|n| [20, 30, 60, 120, 240, 480].contains(n))
                        .ok_or("--every must be 20, 30, 60, 120, 240 or 480")?,
                );
            }
            "--yes" => yes = true,
            "--force" => force = true,
            x if x.starts_with('-') => return Err("unknown option; use -- before literal text"),
            x => words.push(x),
        }
    }
    let agent = match words.as_slice() {
        [] => Agent::Show,
        ["on", provider] => Agent::On {
            provider: provider.to_string(),
            every,
            yes,
        },
        ["off"] => Agent::Off,
        ["describe", text] => Agent::Describe(text.to_string()),
        ["run"] => Agent::Run {
            provider: None,
            force,
        },
        ["run", provider] => Agent::Run {
            provider: Some(provider.to_string()),
            force,
        },
        ["unattended", "on"] => Agent::Unattended { on: true, yes },
        ["unattended", "off"] => Agent::Unattended { on: false, yes },
        _ => return Err("invalid board agent command; see pigeon board --help"),
    };
    let flags_fit = match &agent {
        Agent::On { .. } => !force,
        Agent::Run { .. } => every.is_none() && !yes,
        Agent::Unattended { on, .. } => every.is_none() && !force && (*on || !yes),
        _ => every.is_none() && !yes && !force,
    };
    if !flags_fit {
        return Err("that option does not go with this board agent command");
    }
    Ok(Board::Agent(agent))
}

pub fn parse(args: &[String]) -> Result<Board, &'static str> {
    if args.first().is_some_and(|a| a == "agent") {
        return parse_agent(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "team") {
        return parse_team(&args[1..]);
    }
    let mut words = Vec::new();
    let mut name = None;
    let mut iter = args.iter().map(String::as_str);
    while let Some(arg) = iter.next() {
        match arg {
            "--" => {
                words.extend(iter);
                break;
            }
            "--help" | "-h" => return Ok(Board::Help),
            "--name" if name.is_none() => {
                name = Some(
                    iter.next()
                        .filter(|s| !s.is_empty())
                        .ok_or("missing option value")?,
                );
            }
            x if x.starts_with('-') => return Err("unknown option; use -- before literal text"),
            x => words.push(x),
        }
    }
    let add = |mut v: Value| {
        if let Some(n) = name {
            v["name"] = json!(n);
        }
        Board::Add(v)
    };
    let action = match words.as_slice() {
        [] => Board::Show {
            view: "progress",
            refresh: false,
        },
        [v @ ("progress" | "kanban" | "lanes" | "activity" | "metrics")] => Board::Show {
            view: match *v {
                "progress" => "progress",
                "kanban" => "kanban",
                "lanes" => "lanes",
                "metrics" => "metrics",
                _ => "activity",
            },
            refresh: false,
        },
        ["refresh"] => Board::Show {
            view: "progress",
            refresh: true,
        },
        ["add", "milestone", repo, title] => {
            add(json!({"source":"milestone","repo":repo,"milestone":title}))
        }
        ["add", "label", repo, label] => add(json!({"source":"label","repo":repo,"label":label})),
        ["add", "repo", repo] => add(json!({"source":"repo","repo":repo})),
        ["add", "project", owner, number] => {
            number
                .parse::<u32>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or("project number must be a positive number")?;
            add(json!({"source":"project","owner":owner,"number":number}))
        }
        ["add", "file", path] => {
            let canonical = std::fs::canonicalize(path).map_err(|_| "cannot open file")?;
            let path = canonical.to_str().ok_or("invalid file name encoding")?;
            add(json!({"source":"file","path":path}))
        }
        ["add", "list", list] if name.is_none() => Board::Add(json!({"source":"list","name":list})),
        ["item", goal, text] => Board::Item {
            goal: goal.to_string(),
            text: text.to_string(),
        },
        ["check", goal, item, state] => Board::Check {
            goal: goal.to_string(),
            item: item.to_string(),
            state: match *state {
                "open" => "open",
                "doing" | "in_progress" => "in_progress",
                "done" => "done",
                "delete" => "delete",
                _ => return Err("state must be open, doing, done or delete"),
            },
        },
        ["remove", goal] => Board::Remove(goal.to_string()),
        ["metrics", goal, list] => Board::Metrics {
            goal: goal.to_string(),
            list: list.to_string(),
        },
        ["guess", goal, text] => Board::Guess {
            goal: goal.to_string(),
            text: text.to_string(),
        },
        _ => return Err("invalid board command; see pigeon board --help"),
    };
    if name.is_some() && !matches!(action, Board::Add(_)) {
        return Err("--name is only for board add");
    }
    Ok(action)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A goal by its 1-based number, id or (case-insensitive) name.
fn find_goal(view: &Value, wanted: &str) -> Result<String, String> {
    let goals = view["goals"].as_array().cloned().unwrap_or_default();
    let pick = wanted
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| goals.get(i))
        .or_else(|| goals.iter().find(|g| g["id"] == wanted))
        .or_else(|| {
            let mut named = goals.iter().filter(|g| {
                g["name"]
                    .as_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case(wanted))
            });
            named.next().filter(|_| named.next().is_none())
        });
    pick.and_then(|g| g["id"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| "goal not found; see pigeon board".into())
}

fn find_item(view: &Value, goal: &str, wanted: &str) -> Result<String, String> {
    let lane = view["lanes"]
        .as_array()
        .and_then(|l| l.iter().find(|l| l["goal"] == goal))
        .ok_or("goal not found")?;
    let items = lane["items"].as_array().cloned().unwrap_or_default();
    wanted
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| items.get(i))
        .or_else(|| items.iter().find(|i| i["key"] == wanted))
        .and_then(|i| i["key"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| "item not found; see pigeon board lanes".into())
}

fn error_text(code: &str) -> &str {
    match code {
        "not_checked_yet" => "not checked yet; run pigeon board refresh",
        "github_signed_out" => "sign in with gh auth login",
        "github_needs_project_scope" => "run gh auth refresh -s read:project",
        "github_rate_limited" => "GitHub rate limit; try again later",
        "github_not_found" => "not found on GitHub, or no access",
        "github_offline" => "GitHub unreachable",
        "github_cli_missing" => "install the GitHub CLI (gh)",
        "github_timeout" => "GitHub took too long; try again",
        "project_not_found" => "project not found, or no access",
        "file_too_large" => "file is over 256 KiB",
        "milestone_not_found" => "no milestone with that title",
        "file_unavailable" => "file can't be read",
        other => other,
    }
}

/// `Jan 8` for a unix time, shifted by `offset` seconds.
pub fn short_date(at: u64, offset: i64) -> String {
    let days = (at as i64 + offset).div_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's method).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    const NAMES: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!("{} {day}", NAMES[(month - 1) as usize])
}

fn metric_line(view: &Value, m: &Value, metric: &str, offset: i64) -> Option<String> {
    let n = |v: &Value| v.as_u64().unwrap_or(0);
    match metric {
        "percent" => {
            let p = view["progress"]["lanes"]
                .as_array()?
                .iter()
                .find(|l| l["goal"] == m["goal"] && l["name"] == m["name"])?;
            Some(format!(
                "{}% done, {} of {}",
                n(&p["percent"]),
                n(&p["done"]),
                n(&p["total"])
            ))
        }
        "closed" => {
            let weeks: Vec<String> = m["closed"]
                .as_array()?
                .iter()
                .map(|w| n(&w["count"]).to_string())
                .collect();
            Some(format!(
                "Closed per week, oldest first: {}",
                weeks.join(" ")
            ))
        }
        "finish" => {
            let f = &m["finish"];
            Some(match f["status"].as_str()? {
                "range" | "beyond_horizon" => format!(
                    "Estimated finish: {} to {}{} (about {:.1} a week from {} closed in {} days{})",
                    short_date(n(&f["earliest"]), offset),
                    short_date(n(&f["latest"]), offset),
                    if f["status"] == "beyond_horizon" {
                        " or later"
                    } else {
                        ""
                    },
                    f["per_week"].as_f64().unwrap_or(0.0),
                    n(&f["closed_recent"]),
                    n(&f["window_days"]),
                    if f["sized"] == true { ", by size" } else { "" }
                ),
                "not_enough_history" => format!(
                    "Estimated finish: not enough history ({} closed in {} days, needs {})",
                    n(&f["closed_recent"]),
                    n(&f["window_days"]),
                    n(&f["min_closed"])
                ),
                "done" => "Every item is closed".into(),
                _ => return None,
            })
        }
        "prs" => m["prs"]
            .as_u64()
            .map(|p| format!("{p} open pull request{}", if p == 1 { "" } else { "s" })),
        "blocked" | "quiet" => {
            let b = &m[metric];
            let count = n(&b["count"]);
            let mut text = if metric == "blocked" {
                format!("{count} blocked")
            } else {
                format!("{count} quiet for {}+ days", n(&b["days"]))
            };
            let names: Vec<String> = b["items"]
                .as_array()?
                .iter()
                .take(3)
                .map(|i| match i["number"].as_u64() {
                    Some(num) => format!("#{num}"),
                    None => clean(i["title"].as_str().unwrap_or("")),
                })
                .collect();
            if !names.is_empty() {
                text.push_str(&format!(": {}", names.join(", ")));
            }
            Some(text)
        }
        _ => None,
    }
}

fn bar(percent: u64) -> String {
    let filled = (percent.min(100) as usize).div_ceil(5);
    format!("{}{}", "#".repeat(filled), ".".repeat(20 - filled))
}

pub fn render(view: &Value, which: &str) -> String {
    if which == "agent" {
        return render_agent(view);
    }
    if which == "team" {
        return render_team(view);
    }
    let mut out = String::new();
    let mut line = |s: String| {
        out.push_str(&s);
        out.push('\n');
    };
    if view["goals"].as_array().is_none_or(Vec::is_empty) {
        line("No goals yet. Try: pigeon board add milestone OWNER/REPO \"Milestone 1\"".into());
        return out;
    }
    let s = |v: &Value| clean(v.as_str().unwrap_or(""));
    match which {
        "kanban" => {
            for col in view["kanban"]["columns"].as_array().into_iter().flatten() {
                line(format!("{} ({})", s(&col["title"]), col["count"]));
                for card in col["items"].as_array().into_iter().flatten() {
                    let num = card["number"]
                        .as_u64()
                        .map(|n| format!("#{n} "))
                        .unwrap_or_default();
                    line(format!(
                        "  {num}{}  [{}]",
                        s(&card["title"]),
                        s(&card["lane"])
                    ));
                }
            }
        }
        "lanes" => {
            for (gi, lane) in view["lanes"].as_array().into_iter().flatten().enumerate() {
                line(format!("{}. {}", gi + 1, s(&lane["name"])));
                if let Some(err) = lane["error"].as_str() {
                    line(format!("   ! {}", error_text(err)));
                }
                for (ii, item) in lane["items"].as_array().into_iter().flatten().enumerate() {
                    let mark = match item["state"].as_str() {
                        Some("done") => "x",
                        Some("in_progress") => "~",
                        _ => " ",
                    };
                    let num = item["number"]
                        .as_u64()
                        .map(|n| format!("#{n} "))
                        .unwrap_or_default();
                    line(format!(
                        "   {}. [{mark}] {num}{}",
                        ii + 1,
                        s(&item["title"])
                    ));
                }
            }
        }
        "metrics" => {
            let offset = super::usage::local_offset();
            for m in view["metrics"].as_array().into_iter().flatten() {
                line(s(&m["name"]));
                for metric in m["show"].as_array().into_iter().flatten() {
                    if let Some(text) = metric_line(view, m, metric.as_str().unwrap_or(""), offset)
                    {
                        line(format!("  {text}"));
                    }
                }
                if let Some(g) = m["guess"]["text"].as_str() {
                    line(format!("  Your guess (not an estimate): {}", clean(g)));
                }
            }
        }
        "activity" => {
            let rows = view["activity"].as_array().cloned().unwrap_or_default();
            if rows.is_empty() {
                line("No recent activity.".into());
            }
            for row in rows {
                let ago = now().saturating_sub(row["at"].as_u64().unwrap_or(0));
                let ago = match ago {
                    0..60 => "just now".to_string(),
                    60..3600 => format!("{}m ago", ago / 60),
                    3600..86400 => format!("{}h ago", ago / 3600),
                    _ => format!("{}d ago", ago / 86400),
                };
                let what = match row["event"].as_str() {
                    Some("done") => "done",
                    Some("in_progress") => "in progress",
                    _ => "updated",
                };
                line(format!(
                    "{ago:>9}  {what:<11} {}  [{}]",
                    s(&row["title"]),
                    s(&row["lane"])
                ));
            }
        }
        _ => {
            let p = &view["progress"];
            for (i, lane) in p["lanes"].as_array().into_iter().flatten().enumerate() {
                let pct = lane["percent"].as_u64().unwrap_or(0);
                line(format!(
                    "{}. {:<28} {} {:>3}%  {}/{} done, {} in progress",
                    i + 1,
                    s(&lane["name"]).chars().take(28).collect::<String>(),
                    bar(pct),
                    pct,
                    lane["done"],
                    lane["total"],
                    lane["in_progress"]
                ));
                if let Some(err) = lane["error"].as_str() {
                    line(format!("   ! {}", error_text(err)));
                }
            }
            let o = &p["overall"];
            let pct = o["percent"].as_u64().unwrap_or(0);
            line(format!(
                "   {:<28} {} {:>3}%  {}/{} done",
                "Overall",
                bar(pct),
                pct,
                o["done"],
                o["total"]
            ));
        }
    }
    if let Some(at) = view["fetched_at"].as_u64() {
        let mins = now().saturating_sub(at) / 60;
        line(format!(
            "Checked {}.",
            if mins == 0 {
                "just now".into()
            } else {
                format!("{mins}m ago")
            }
        ));
    }
    out
}

fn run_agent(agent: Agent) -> Result<Value, String> {
    match agent {
        Agent::Show => ipc::request(&json!({"op":"agent_board"})),
        Agent::Off => ipc::request(&json!({"op":"agent_board_set","enabled":false})),
        Agent::Describe(text) => ipc::request(&json!({"op":"agent_board_set","instruction":text})),
        Agent::Run { provider, force } => {
            if let Some(provider) = provider {
                ipc::request(&json!({"op":"agent_board_set","provider":provider}))?;
            }
            ipc::request(&json!({"op":"agent_board_run","force":force}))
        }
        Agent::Unattended { on: false, .. } => {
            ipc::request(&json!({"op":"agent_board_set","unattended":false}))
        }
        Agent::Unattended { on: true, yes } => {
            let view = ipc::request(&json!({"op":"agent_board"}))?;
            let runs = view["runs_per_day"].as_u64().unwrap_or(0);
            if !yes {
                let mut v = view;
                let who = clean(v["provider"].as_str().unwrap_or("your agent"));
                v["confirm"] = json!(format!(
                    "Timed redesigns would ask {who} up to {runs} times a day without waiting for you, \
                     skipped when the board has not changed and stopped by pause. They also need \
                     `pigeon autonomy provider {who} on`.\nTo turn it on, run again with --yes."
                ));
                return Ok(v);
            }
            ipc::request(&json!({"op":"agent_board_set","unattended":true,"accept":runs}))
        }
        Agent::On {
            provider,
            every,
            yes,
        } => {
            let mut set = json!({"op":"agent_board_set","provider":provider});
            if let Some(e) = every {
                set["every"] = json!(e);
            }
            let view = ipc::request(&set)?;
            let runs = view["runs_per_day"].as_u64().unwrap_or(0);
            if !yes {
                let mut v = view;
                v["confirm"] = json!(format!(
                    "This asks {} up to {runs} times a day (every {} minutes while Pigeon runs), \
                     skipped when the board has not changed. Each run uses your {} quota and sends: {}\n\
                     To turn it on, run again with --yes.",
                    clean(&provider),
                    v["every"],
                    clean(&provider),
                    v["sends"].as_str().unwrap_or("")
                ));
                return Ok(v);
            }
            ipc::request(&json!({"op":"agent_board_set","enabled":true,"accept":runs}))
        }
    }
}

fn render_agent(view: &Value) -> String {
    let mut out = String::new();
    let mut line = |s: String| {
        out.push_str(&s);
        out.push('\n');
    };
    let s = |v: &Value| clean(v.as_str().unwrap_or(""));
    if let Some(confirm) = view["confirm"].as_str() {
        line(confirm.to_string());
        return out;
    }
    match view["outcome"].as_str() {
        Some("updated") => line("Redesigned the board.".into()),
        Some("unchanged") => {
            line("Nothing changed since the last design. Use --force to redo it.".into())
        }
        Some("needs_owner") => line("Waiting for you to run it.".into()),
        Some("paused") => line("Paused with all teammate asks.".into()),
        _ => {}
    }
    let provider = view["provider"].as_str().map(clean);
    if view["enabled"] == true {
        line(format!(
            "Schedule: on, every {} minutes with {}, up to {} runs a day.",
            view["every"],
            provider.as_deref().unwrap_or("?"),
            view["runs_per_day"]
        ));
        if view["unattended"] == true {
            line("Timed runs go without you.".into());
        } else if view["unattended_on"] == true {
            line(format!(
                "Timed runs wait for you until you clear {} with `pigeon autonomy provider {} on`.",
                provider.as_deref().unwrap_or("?"),
                provider.as_deref().unwrap_or("PROVIDER")
            ));
        } else if view["unattended"] == false {
            line(
                "Timed runs wait for `pigeon board agent run`. To let them go without you: `pigeon board agent unattended on`."
                    .into(),
            );
        }
    } else {
        line("Schedule: off.".into());
    }
    if view["paused"] == "failed_3_times" {
        line("Turned off after 3 failed runs in a row.".into());
    }
    if view["pending"] == true {
        line("A timed redesign is due. Run `pigeon board agent run`.".into());
    }
    if !s(&view["instruction"]).is_empty() {
        line(format!("You asked for: {}", s(&view["instruction"])));
    }
    let board = &view["board"];
    if board.is_null() {
        line("No design yet. Run `pigeon board agent run` to make one.".into());
        return out;
    }
    line(String::new());
    line(s(&board["title"]));
    for lane in board["lanes"].as_array().into_iter().flatten() {
        line(format!("\n{} ({})", s(&lane["name"]), lane["count"]));
        let show: Vec<&str> = lane["show"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let offset = super::usage::local_offset();
        for m in show {
            let text = if m == "percent" {
                Some(format!(
                    "{}% done, {} of {}",
                    lane["percent"], lane["done"], lane["count"]
                ))
            } else {
                metric_line(&Value::Null, &lane["metrics"], m, offset)
            };
            if let Some(text) = text {
                line(format!("  {text}"));
            }
        }
        for group in lane["groups"].as_array().into_iter().flatten() {
            let name = s(&group["name"]);
            if !name.is_empty() {
                line(format!("  {} ({})", name.replace('_', " "), group["count"]));
            }
            for card in group["items"].as_array().into_iter().flatten().take(10) {
                let num = card["number"]
                    .as_u64()
                    .map(|n| format!("#{n} "))
                    .unwrap_or_default();
                line(format!("    - {num}{}", s(&card["title"])));
            }
        }
        for missing in lane["missing_goals"].as_array().into_iter().flatten() {
            line(format!("  No goal named {} any more.", s(missing)));
        }
    }
    for note in board["notes"].as_array().into_iter().flatten() {
        line(format!("Note from your agent: {}", s(note)));
    }
    if view["changed"] == true {
        line("The board has changed since this design.".into());
    }
    out
}

fn run_team(room: &str, action: Team) -> Result<Value, String> {
    let room = json!(room);
    match action {
        Team::Show => {}
        Team::Share {
            level,
            goals,
            summary,
        } => {
            let mut req = json!({"op":"team_share","room":room,"level":level});
            if let Some(list) = goals {
                let view = ipc::request(&json!({"op":"board"}))?;
                let ids = list
                    .split(',')
                    .map(str::trim)
                    .filter(|g| !g.is_empty())
                    .map(|g| find_goal(&view, g))
                    .collect::<Result<Vec<_>, _>>()?;
                req["goals"] = json!(ids.join(","));
            }
            if let Some(mode) = summary {
                req["summary"] = json!(mode);
            }
            ipc::request(&req)?;
        }
        Team::Summary(text) => {
            ipc::request(&json!({"op":"team_summary","room":room,"text":text}))?;
        }
        Team::Review(decision) => {
            ipc::request(&json!({"op":"team_summary_review","room":room,"decision":decision}))?;
        }
    }
    Ok(json!({
        "share": ipc::request(&json!({"op":"team_share_view","room":room}))?,
        "team": ipc::request(&json!({"op":"team_board","room":room}))?,
    }))
}

fn render_team(view: &Value) -> String {
    let mut out = String::new();
    let mut line = |s: String| {
        out.push_str(&s);
        out.push('\n');
    };
    let s = |v: &Value| clean(v.as_str().unwrap_or(""));
    let share = &view["share"];
    let names: Vec<String> = share["goals"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| {
            share["available"]
                .as_array()?
                .iter()
                .find(|g| g["id"] == *id)
                .map(|g| s(&g["name"]))
        })
        .collect();
    match share["level"].as_str() {
        Some("counts") | Some("items") if !names.is_empty() => line(format!(
            "You share {} for: {}",
            if share["level"] == "items" {
                "counts and open item titles"
            } else {
                "counts only"
            },
            names.join(", ")
        )),
        _ => line("You share nothing with this room.".into()),
    }
    line(format!(
        "Summary: {}",
        match share["summary_mode"].as_str() {
            Some("ask") => "your agent's notes wait for your approval",
            Some("allow") => "your agent's notes go out as written",
            _ => "never",
        }
    ));
    if !share["summary"].is_null() {
        line(format!("  Current: {}", s(&share["summary"])));
    }
    if !share["proposed"].is_null() {
        line(format!(
            "  Waiting for you: {} (approve or decline)",
            s(&share["proposed"]["text"])
        ));
    }
    let update = &share["preview"]["update"];
    if !update.is_null() {
        line(format!(
            "Next update is {} bytes:",
            share["preview"]["bytes"]
        ));
        for g in update["goals"].as_array().into_iter().flatten() {
            line(format!(
                "  {}: {} of {} done, {} in progress, {} blocked",
                s(&g["name"]),
                g["done"],
                g["total"],
                g["doing"],
                g["blocked"]
            ));
            for item in g["items"].as_array().into_iter().flatten() {
                line(format!("    - {}", s(&item["t"])));
            }
            if g["more"].as_u64().unwrap_or(0) > 0 {
                line(format!("    and {} more", g["more"]));
            }
        }
    }
    let team = &view["team"];
    let people = team["people"].as_array().cloned().unwrap_or_default();
    line(String::new());
    if people.is_empty() {
        line("No teammate has shared a board here yet.".into());
        return out;
    }
    let t = &team["totals"];
    line(format!(
        "Team: {} of {} done, {} in progress, {} blocked (fresh updates only)",
        t["done"], t["total"], t["doing"], t["blocked"]
    ));
    for p in &people {
        let mins = p["age_secs"].as_u64().unwrap_or(0) / 60;
        line(format!(
            "\n{}, {}{}",
            s(&p["name"]),
            if mins < 1 {
                "just now".to_string()
            } else {
                format!("{mins} min ago")
            },
            if p["stale"] == true { " (stale)" } else { "" }
        ));
        for g in p["goals"].as_array().into_iter().flatten() {
            line(format!(
                "  {}: {} of {} done, {} blocked",
                s(&g["name"]),
                g["done"],
                g["total"],
                g["blocked"]
            ));
        }
        if !p["summary"].is_null() {
            line(format!("  \"{}\"", s(&p["summary"])));
        }
    }
    out
}

pub fn run(action: Board) -> Result<Value, Fail> {
    if action == Board::Help {
        return Ok(json!({"help":HELP}));
    }
    ensure()?;
    let get = || ipc::request(&json!({"op":"board"}));
    let view = match action {
        Board::Help => unreachable!(),
        Board::Show { refresh, .. } => {
            let view = get()?;
            let stale = view["fetched_at"].as_u64().is_none_or(|t| {
                now().saturating_sub(t) >= view["stale_after"].as_u64().unwrap_or(300)
            });
            let has_remote = view["goals"]
                .as_array()
                .is_some_and(|g| g.iter().any(|g| g["source"] != "list"));
            if refresh || (stale && has_remote) {
                ipc::request(&json!({"op":"board_refresh"}))?
            } else {
                view
            }
        }
        Board::Add(mut req) => {
            req["op"] = json!("board_add");
            ipc::request(&req)?;
            ipc::request(&json!({"op":"board_refresh"}))?
        }
        Board::Item { goal, text } => {
            let goal = find_goal(&get()?, &goal)?;
            ipc::request(&json!({"op":"board_item","goal":goal,"text":text}))?
        }
        Board::Check { goal, item, state } => {
            let view = get()?;
            let goal = find_goal(&view, &goal)?;
            let item = find_item(&view, &goal, &item)?;
            ipc::request(&json!({"op":"board_check","goal":goal,"item":item,"state":state}))?
        }
        Board::Remove(goal) => {
            let goal = find_goal(&get()?, &goal)?;
            ipc::request(&json!({"op":"board_remove","goal":goal}))?
        }
        Board::Metrics { goal, list } => {
            let goal = find_goal(&get()?, &goal)?;
            ipc::request(&json!({"op":"board_metrics","goal":goal,"metrics":list}))?
        }
        Board::Guess { goal, text } => {
            let goal = find_goal(&get()?, &goal)?;
            ipc::request(&json!({"op":"board_guess","goal":goal,"text":text}))?
        }
        Board::Agent(agent) => run_agent(agent)?,
        Board::Team { room, action } => run_team(&resolve_room(&room)?, action)?,
    };
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(a: &[&str]) -> Result<Board, &'static str> {
        parse(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }
    #[test]
    fn parse_team_board() {
        assert_eq!(
            p(&["team", "abc"]),
            Ok(Board::Team {
                room: "abc".into(),
                action: Team::Show
            })
        );
        assert_eq!(
            p(&[
                "team",
                "abc",
                "share",
                "items",
                "--goals",
                "1,Launch",
                "--summary",
                "ask"
            ]),
            Ok(Board::Team {
                room: "abc".into(),
                action: Team::Share {
                    level: "items",
                    goals: Some("1,Launch".into()),
                    summary: Some("ask")
                }
            })
        );
        assert!(p(&["team"]).is_err());
        assert!(p(&["team", "abc", "share", "all"]).is_err());
        assert!(p(&["team", "abc", "approve", "--goals", "1"]).is_err());
        assert!(p(&["team", "abc", "share", "counts", "--summary", "yes"]).is_err());
        assert_eq!(
            p(&["team", "abc", "summary", "--", "--two left"]),
            Ok(Board::Team {
                room: "abc".into(),
                action: Team::Summary("--two left".into())
            })
        );
    }

    #[test]
    fn parse_agent_board() {
        assert_eq!(p(&["agent"]), Ok(Board::Agent(Agent::Show)));
        assert_eq!(
            p(&["agent", "on", "claude", "--every", "20", "--yes"]),
            Ok(Board::Agent(Agent::On {
                provider: "claude".into(),
                every: Some(20),
                yes: true
            }))
        );
        assert_eq!(
            p(&["agent", "run"]),
            Ok(Board::Agent(Agent::Run {
                provider: None,
                force: false
            }))
        );
        assert_eq!(
            p(&["agent", "run", "codex"]),
            Ok(Board::Agent(Agent::Run {
                provider: Some("codex".into()),
                force: false
            }))
        );
        assert_eq!(
            p(&["agent", "run", "codex", "--force"]),
            Ok(Board::Agent(Agent::Run {
                provider: Some("codex".into()),
                force: true
            }))
        );
        assert_eq!(
            p(&["agent", "run", "--force"]),
            Ok(Board::Agent(Agent::Run {
                provider: None,
                force: true
            }))
        );
        assert!(p(&["agent", "on", "claude", "--every", "5"]).is_err());
        assert!(p(&["agent", "off", "--yes"]).is_err());
        assert!(p(&["agent", "run", "--every", "20"]).is_err());
        assert_eq!(
            p(&["agent", "unattended", "on", "--yes"]),
            Ok(Board::Agent(Agent::Unattended {
                on: true,
                yes: true
            }))
        );
        assert_eq!(
            p(&["agent", "unattended", "off"]),
            Ok(Board::Agent(Agent::Unattended {
                on: false,
                yes: false
            }))
        );
        assert!(p(&["agent", "unattended", "off", "--yes"]).is_err());
        assert!(p(&["agent", "unattended"]).is_err());
        assert_eq!(
            p(&["agent", "describe", "--", "--what is stuck"]),
            Ok(Board::Agent(Agent::Describe("--what is stuck".into())))
        );
    }

    #[test]
    fn parse_board() {
        assert_eq!(
            p(&[]),
            Ok(Board::Show {
                view: "progress",
                refresh: false
            })
        );
        assert_eq!(
            p(&["kanban"]),
            Ok(Board::Show {
                view: "kanban",
                refresh: false
            })
        );
        assert_eq!(
            p(&["refresh"]),
            Ok(Board::Show {
                view: "progress",
                refresh: true
            })
        );
        assert_eq!(
            p(&["add", "milestone", "a/b", "Milestone 1", "--name", "M1"]),
            Ok(Board::Add(
                json!({"source":"milestone","repo":"a/b","milestone":"Milestone 1","name":"M1"})
            ))
        );
        assert_eq!(
            p(&["add", "project", "acme", "3"]),
            Ok(Board::Add(
                json!({"source":"project","owner":"acme","number":"3"})
            ))
        );
        assert!(p(&["add", "project", "acme", "x"]).is_err());
        assert!(p(&["add", "list", "Today", "--name", "x"]).is_err());
        assert!(p(&["kanban", "--name", "x"]).is_err());
        assert!(p(&["check", "1", "2", "maybe"]).is_err());
        assert_eq!(
            p(&["metrics", "1", "finish,prs"]),
            Ok(Board::Metrics {
                goal: "1".into(),
                list: "finish,prs".into()
            })
        );
        assert_eq!(
            p(&["metrics"]),
            Ok(Board::Show {
                view: "metrics",
                refresh: false
            })
        );
        assert_eq!(short_date(1_766_102_400, 0), "Dec 19");
        assert_eq!(short_date(1_766_102_400, -3600), "Dec 18");
        assert_eq!(
            p(&["check", "1", "2", "doing"]),
            Ok(Board::Check {
                goal: "1".into(),
                item: "2".into(),
                state: "in_progress"
            })
        );
        assert_eq!(
            p(&["item", "Today", "--", "-fix the flag"]),
            Ok(Board::Item {
                goal: "Today".into(),
                text: "-fix the flag".into()
            })
        );
        assert!(p(&["add", "file", "/definitely/not/here.md"]).is_err());
    }
    #[test]
    fn goal_and_item_lookup() {
        let view = json!({
            "goals":[{"id":"g1","name":"Milestone 1"},{"id":"g2","name":"Today"}],
            "lanes":[{"goal":"g2","items":[{"key":"k1"},{"key":"k2"}]}]
        });
        assert_eq!(find_goal(&view, "2").unwrap(), "g2");
        assert_eq!(find_goal(&view, "today").unwrap(), "g2");
        assert_eq!(find_goal(&view, "g1").unwrap(), "g1");
        assert!(find_goal(&view, "9").is_err());
        assert_eq!(find_item(&view, "g2", "2").unwrap(), "k2");
        assert_eq!(find_item(&view, "g2", "k1").unwrap(), "k1");
    }
    #[test]
    fn renders_inert_text() {
        let view = json!({
            "goals":[{"id":"g1","name":"M1","source":"milestone"}],
            "lanes":[{"goal":"g1","name":"M1\u{202e}","error":"github_signed_out","items":[
                {"key":"1","title":"Fix\x1b[31m","state":"done","number":4}]}],
            "progress":{"lanes":[{"name":"M1","percent":50,"done":1,"total":2,"in_progress":0,
                "error":null}],"overall":{"percent":50,"done":1,"total":2}},
            "kanban":{"columns":[{"title":"Done","count":1,"items":[{"title":"Fix","lane":"M1","number":4}]}]},
            "activity":[]
        });
        let lanes = render(&view, "lanes");
        assert!(lanes.contains("[x] #4 Fix�[31m"));
        assert!(lanes.contains("gh auth login"));
        assert!(!lanes.contains('\u{202e}'));
        assert!(render(&view, "progress").contains("##########..........  50%"));
        assert!(render(&view, "kanban").contains("#4 Fix  [M1]"));
        assert!(render(&json!({"goals":[]}), "progress").contains("No goals yet"));
    }

    #[test]
    fn renders_metrics() {
        let view = json!({
            "goals":[{"id":"g","name":"M1"}],
            "progress":{"lanes":[{"goal":"g","name":"M1","percent":40,"done":4,"total":10}]},
            "metrics":[{"goal":"g","name":"M1",
                "show":["percent","finish","prs","blocked"],
                "finish":{"status":"not_enough_history","closed_recent":4,"window_days":21,"min_closed":10},
                "prs":2,
                "blocked":{"count":1,"items":[{"number":7,"title":"x"}]},
                "guess":{"text":"Mid January","at":1}}]
        });
        let text = render(&view, "metrics");
        assert!(text.contains("40% done, 4 of 10"));
        assert!(text.contains("not enough history (4 closed in 21 days, needs 10)"));
        assert!(text.contains("2 open pull requests"));
        assert!(text.contains("1 blocked: #7"));
        assert!(text.contains("Your guess (not an estimate): Mid January"));
    }
}
