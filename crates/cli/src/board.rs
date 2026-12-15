//! `pigeon board`: the owner's roadmap board in the terminal.
use super::commands::{clean, ensure};
use pigeon_daemon::ipc;
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};

pub const HELP: &str = r#"pigeon board [progress|kanban|lanes|activity]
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

GOAL is a goal's number, id or name. ITEM is an item's number or id.
GitHub goals use your signed-in gh CLI, read only."#;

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
}

pub fn parse(args: &[String]) -> Result<Board, &'static str> {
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
        [v @ ("progress" | "kanban" | "lanes" | "activity")] => Board::Show {
            view: match *v {
                "progress" => "progress",
                "kanban" => "kanban",
                "lanes" => "lanes",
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

fn bar(percent: u64) -> String {
    let filled = (percent.min(100) as usize).div_ceil(5);
    format!("{}{}", "#".repeat(filled), ".".repeat(20 - filled))
}

pub fn render(view: &Value, which: &str) -> String {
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

pub fn run(action: Board) -> Result<Value, String> {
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
}
