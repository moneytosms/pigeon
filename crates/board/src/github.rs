//! GitHub sources, read through the owner's own `gh` login. The caller
//! supplies the transport so the parsing stays testable without a network.
use crate::{Goal, Item, Lane, MAX_ITEMS, MAX_TEXT, Source, State, clean, unix};
use serde_json::Value;

const PAGE: usize = 100;
const MAX_PAGES: usize = MAX_ITEMS / PAGE;

/// One `gh api` call. `args` never contains a shell string: each element is
/// one argv entry after `gh api`.
pub trait Gh {
    fn api(&mut self, args: &[String]) -> Result<Value, String>;
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn github_url(v: &Value) -> Option<String> {
    v.as_str()
        .filter(|u| u.starts_with("https://github.com/") && u.len() <= 512)
        .filter(|u| u.bytes().all(|b| b.is_ascii_graphic()))
        .map(str::to_owned)
}

fn in_progress_label(name: &str) -> bool {
    let n = name.to_ascii_lowercase().replace(['-', '_'], " ");
    n.contains("in progress") || n == "wip" || n == "doing" || n.contains("in review")
}

/// A REST issue as a board item. Pull requests are skipped.
pub fn issue(v: &Value) -> Option<Item> {
    if !v["pull_request"].is_null() {
        return None;
    }
    let number = v["number"].as_u64()?;
    let assignees: Vec<String> = v["assignees"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["login"].as_str())
        .filter(|l| crate::valid_login(l) || l.ends_with("[bot]"))
        .take(5)
        .map(str::to_owned)
        .collect();
    let labels: Vec<String> = v["labels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| l["name"].as_str())
        .take(MAX_LABELS)
        .map(|l| clean(l, 50))
        .collect();
    let labelled = labels.iter().any(|l| in_progress_label(l));
    let state = match v["state"].as_str()? {
        "closed" => State::Done,
        _ if labelled || !assignees.is_empty() => State::InProgress,
        _ => State::Open,
    };
    Some(Item {
        key: format!("#{number}"),
        title: clean(v["title"].as_str().unwrap_or(""), MAX_TEXT),
        state,
        url: github_url(&v["html_url"]),
        number: Some(number),
        assignees,
        updated_at: v["updated_at"].as_str().and_then(unix),
        closed_at: v["closed_at"].as_str().and_then(unix),
        labels,
    })
}

const MAX_LABELS: usize = 10;

/// Issues, plus how many pull requests in the same listing are still open.
fn issues(gh: &mut dyn Gh, repo: &str, query: &str) -> Result<(Vec<Item>, u64), String> {
    let mut out = Vec::new();
    let mut prs = 0;
    for page in 1..=MAX_PAGES {
        let path = format!("repos/{repo}/issues?state=all&per_page={PAGE}&page={page}{query}");
        let v = gh.api(&[path])?;
        let rows = v.as_array().ok_or("github_failed")?;
        prs += rows
            .iter()
            .filter(|r| !r["pull_request"].is_null() && r["state"] == "open")
            .count() as u64;
        out.extend(rows.iter().filter_map(issue));
        if rows.len() < PAGE {
            break;
        }
    }
    Ok((out, prs))
}

fn milestone_number(gh: &mut dyn Gh, repo: &str, title: &str) -> Result<u64, String> {
    for page in 1..=MAX_PAGES {
        let v = gh.api(&[format!(
            "repos/{repo}/milestones?state=all&per_page={PAGE}&page={page}"
        )])?;
        let rows = v.as_array().ok_or("github_failed")?;
        if let Some(n) = rows
            .iter()
            .find(|m| {
                m["title"]
                    .as_str()
                    .is_some_and(|t| t.trim().eq_ignore_ascii_case(title.trim()))
            })
            .and_then(|m| m["number"].as_u64())
        {
            return Ok(n);
        }
        if rows.len() < PAGE {
            break;
        }
    }
    Err("milestone_not_found".into())
}

const PROJECT_QUERY: &str = "query($owner:String!,$number:Int!,$cursor:String){repositoryOwner(login:$owner){...on User{projectV2(number:$number){...P}}...on Organization{projectV2(number:$number){...P}}}}fragment P on ProjectV2{title items(first:100,after:$cursor){pageInfo{hasNextPage endCursor}nodes{id updatedAt status:fieldValueByName(name:\"Status\"){...on ProjectV2ItemFieldSingleSelectValue{name}}content{...on Issue{title url state number closedAt updatedAt assignees(first:5){nodes{login}}}...on PullRequest{title url state number closedAt updatedAt assignees(first:5){nodes{login}}}...on DraftIssue{title updatedAt}}}}}";

fn status_state(status: &str) -> Option<State> {
    let s = status.to_ascii_lowercase();
    if ["done", "complete", "closed", "shipped", "released"]
        .iter()
        .any(|w| s.contains(w))
    {
        Some(State::Done)
    } else if ["progress", "doing", "review", "wip", "active"]
        .iter()
        .any(|w| s.contains(w))
    {
        Some(State::InProgress)
    } else {
        None
    }
}

/// A Projects (v2) item. The Status column decides first; closed or merged
/// content counts as done whatever its column says.
pub fn project_item(v: &Value) -> Option<Item> {
    let c = &v["content"];
    let title = c["title"].as_str()?;
    let closed = matches!(c["state"].as_str(), Some("CLOSED" | "MERGED"));
    let status = v["status"]["name"].as_str().and_then(status_state);
    let assignees: Vec<String> = c["assignees"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["login"].as_str())
        .filter(|l| crate::valid_login(l))
        .map(str::to_owned)
        .collect();
    let state = if closed {
        State::Done
    } else {
        status.unwrap_or(State::Open)
    };
    let key = match c["number"].as_u64() {
        Some(n) => format!("#{n}"),
        None => clean(v["id"].as_str().unwrap_or("draft"), 64),
    };
    Some(Item {
        key,
        title: clean(title, MAX_TEXT),
        state,
        url: github_url(&c["url"]),
        number: c["number"].as_u64(),
        assignees,
        updated_at: c["updatedAt"]
            .as_str()
            .or(v["updatedAt"].as_str())
            .and_then(unix),
        closed_at: c["closedAt"].as_str().and_then(unix),
        labels: vec![],
    })
}

fn project(gh: &mut dyn Gh, owner: &str, number: u32) -> Result<(String, Vec<Item>), String> {
    let mut out = Vec::new();
    let mut title = None;
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut args = vec![
            "graphql".to_owned(),
            "-f".to_owned(),
            format!("query={PROJECT_QUERY}"),
            "-f".to_owned(),
            format!("owner={owner}"),
            "-F".to_owned(),
            format!("number={number}"),
        ];
        if let Some(c) = &cursor {
            args.extend(["-f".to_owned(), format!("cursor={c}")]);
        }
        let v = gh.api(&args)?;
        let p = &v["data"]["repositoryOwner"]["projectV2"];
        if p.is_null() {
            return Err("project_not_found".into());
        }
        title.get_or_insert_with(|| clean(p["title"].as_str().unwrap_or(""), crate::MAX_NAME));
        out.extend(
            p["items"]["nodes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(project_item),
        );
        let info = &p["items"]["pageInfo"];
        match (info["hasNextPage"].as_bool(), info["endCursor"].as_str()) {
            (Some(true), Some(c)) if c.len() <= 256 && c.bytes().all(|b| b.is_ascii_graphic()) => {
                cursor = Some(c.to_owned())
            }
            _ => break,
        }
    }
    Ok((title.unwrap_or_default(), out))
}

/// Fetch one GitHub goal into its lane. Errors become a lane note, never a
/// failed board.
pub fn fetch(gh: &mut dyn Gh, goal: &Goal) -> Option<Lane> {
    let result = match &goal.source {
        Source::Milestone { repo, milestone } => milestone_number(gh, repo, milestone)
            .and_then(|n| issues(gh, repo, &format!("&milestone={n}")))
            .map(|(i, p)| (i, Some(p))),
        Source::Label { repo, label } => {
            issues(gh, repo, &format!("&labels={}", enc(label))).map(|(i, p)| (i, Some(p)))
        }
        Source::Repo { repo } => issues(gh, repo, "").map(|(i, p)| (i, Some(p))),
        Source::Project { owner, number } => {
            project(gh, owner, *number).map(|(_, items)| (items, None))
        }
        _ => return None,
    };
    Some(match result {
        Ok((mut items, prs_open)) => {
            items.truncate(MAX_ITEMS);
            Lane {
                goal: goal.id.clone(),
                name: goal.name.clone(),
                items,
                error: None,
                prs_open,
            }
        }
        Err(e) => Lane {
            goal: goal.id.clone(),
            name: goal.name.clone(),
            items: vec![],
            error: Some(e),
            prs_open: None,
        },
    })
}

/// Turn `gh` stderr into a short reason the UI can explain.
pub fn reason(stderr: &str) -> &'static str {
    let s = stderr.to_ascii_lowercase();
    if s.contains("gh auth login") || s.contains("not logged") || s.contains("authentication") {
        "github_signed_out"
    } else if s.contains("read:project") || s.contains("insufficient_scopes") {
        "github_needs_project_scope"
    } else if s.contains("rate limit") {
        "github_rate_limited"
    } else if s.contains("not found") || s.contains("http 404") || s.contains("could not resolve") {
        "github_not_found"
    } else if s.contains("could not connect") || s.contains("dial tcp") || s.contains("timeout") {
        "github_offline"
    } else {
        "github_failed"
    }
}
