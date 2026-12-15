use super::*;
use crate::github::{Gh, fetch, issue, project_item, reason};
use std::collections::VecDeque;

struct Fake {
    calls: Vec<Vec<String>>,
    replies: VecDeque<Result<Value, String>>,
}
impl Gh for Fake {
    fn api(&mut self, args: &[String]) -> Result<Value, String> {
        self.calls.push(args.to_vec());
        self.replies.pop_front().unwrap_or(Ok(json!([])))
    }
}
fn fake(replies: Vec<Result<Value, String>>) -> Fake {
    Fake {
        calls: vec![],
        replies: replies.into(),
    }
}
fn goal(source: Source) -> Goal {
    Goal {
        id: "g1".into(),
        name: "Milestone 1".into(),
        source,
        metrics: vec![],
        guess: None,
    }
}
fn raw(n: u64, state: &str) -> Value {
    json!({"number":n,"title":format!("Issue {n}"),"state":state,
        "html_url":format!("https://github.com/o/r/issues/{n}"),
        "updated_at":"2026-12-10T10:00:00Z","closed_at": if state=="closed" {json!("2026-12-11T10:00:00Z")} else {Value::Null},
        "assignees":[],"labels":[]})
}

#[test]
fn issue_states() {
    assert_eq!(issue(&raw(1, "open")).unwrap().state, State::Open);
    assert_eq!(issue(&raw(2, "closed")).unwrap().state, State::Done);
    let mut assigned = raw(3, "open");
    assigned["assignees"] = json!([{"login":"ada"}]);
    let item = issue(&assigned).unwrap();
    assert_eq!(item.state, State::InProgress);
    assert_eq!(item.assignees, vec!["ada"]);
    let mut labelled = raw(4, "open");
    labelled["labels"] = json!([{"name":"In-Progress"}]);
    assert_eq!(issue(&labelled).unwrap().state, State::InProgress);
    let mut pr = raw(5, "open");
    pr["pull_request"] = json!({"url":"x"});
    assert!(issue(&pr).is_none());
    let mut hostile = raw(6, "open");
    hostile["html_url"] = json!("javascript:alert(1)");
    hostile["title"] = json!("a\u{202e}b\nc");
    let item = issue(&hostile).unwrap();
    assert_eq!(item.url, None);
    assert_eq!(item.title, "a\u{fffd}b c");
}

#[test]
fn milestone_fetch_pages_and_counts() {
    let page1: Vec<Value> = (1..=100)
        .map(|n| raw(n, if n % 4 == 0 { "closed" } else { "open" }))
        .collect();
    let page2: Vec<Value> = (101..=110).map(|n| raw(n, "closed")).collect();
    let mut gh = fake(vec![
        Ok(json!([{"title":"Other","number":1},{"title":"milestone 1","number":7}])),
        Ok(json!(page1)),
        Ok(json!(page2)),
    ]);
    let g = goal(Source::Milestone {
        repo: "o/r".into(),
        milestone: "Milestone 1".into(),
    });
    let lane = fetch(&mut gh, &g).unwrap();
    assert_eq!(lane.error, None);
    assert_eq!(lane.items.len(), 110);
    assert!(gh.calls[1][0].contains("milestone=7"));
    assert!(gh.calls[2][0].contains("page=2"));
    let p = progress(&[lane]);
    assert_eq!(p["overall"]["done"], 35);
    assert_eq!(p["overall"]["total"], 110);
    assert_eq!(p["overall"]["percent"], 31);
}

#[test]
fn missing_milestone_and_errors_stay_in_lane() {
    let mut gh = fake(vec![Ok(json!([{"title":"Other","number":1}]))]);
    let g = goal(Source::Milestone {
        repo: "o/r".into(),
        milestone: "Milestone 9".into(),
    });
    assert_eq!(
        fetch(&mut gh, &g).unwrap().error.as_deref(),
        Some("milestone_not_found")
    );
    let mut gh = fake(vec![Err("github_signed_out".into())]);
    let g = goal(Source::Repo { repo: "o/r".into() });
    assert_eq!(
        fetch(&mut gh, &g).unwrap().error.as_deref(),
        Some("github_signed_out")
    );
    assert_eq!(
        reason("To get started with GitHub CLI, please run:  gh auth login"),
        "github_signed_out"
    );
    assert_eq!(reason("HTTP 404: Not Found"), "github_not_found");
    assert_eq!(
        reason("your token has not been granted the required scopes: read:project"),
        "github_needs_project_scope"
    );
}

#[test]
fn label_is_encoded() {
    let mut gh = fake(vec![Ok(json!([]))]);
    let g = goal(Source::Label {
        repo: "o/r".into(),
        label: "phase 1&x".into(),
    });
    fetch(&mut gh, &g).unwrap();
    assert!(gh.calls[0][0].ends_with("&labels=phase%201%26x"));
}

#[test]
fn project_items_and_paging() {
    let node = |n: u64, status: &str, state: &str| {
        json!({"id":format!("PVTI_{n}"),"updatedAt":"2026-12-12T00:00:00Z","status":{"name":status},
            "content":{"title":format!("Card {n}"),"url":format!("https://github.com/o/r/issues/{n}"),
            "state":state,"number":n,"closedAt":null,"updatedAt":"2026-12-12T00:00:00Z","assignees":{"nodes":[]}}})
    };
    assert_eq!(
        project_item(&node(1, "Todo", "OPEN")).unwrap().state,
        State::Open
    );
    assert_eq!(
        project_item(&node(2, "In Progress", "OPEN")).unwrap().state,
        State::InProgress
    );
    assert_eq!(
        project_item(&node(3, "Done", "OPEN")).unwrap().state,
        State::Done
    );
    assert_eq!(
        project_item(&node(4, "Todo", "MERGED")).unwrap().state,
        State::Done
    );
    let draft = json!({"id":"PVTI_d","status":null,"content":{"title":"Draft idea","updatedAt":"2026-12-12T00:00:00Z"}});
    assert_eq!(project_item(&draft).unwrap().key, "PVTI_d");
    let page = |nodes: Vec<Value>, next: bool| {
        json!({"data":{"repositoryOwner":{"projectV2":{"title":"Roadmap","items":{
            "pageInfo":{"hasNextPage":next,"endCursor":"abc"},"nodes":nodes}}}}})
    };
    let mut gh = fake(vec![
        Ok(page(vec![node(1, "Todo", "OPEN")], true)),
        Ok(page(vec![node(2, "Done", "OPEN")], false)),
    ]);
    let g = goal(Source::Project {
        owner: "o".into(),
        number: 3,
    });
    let lane = fetch(&mut gh, &g).unwrap();
    assert_eq!(lane.items.len(), 2);
    assert_eq!(gh.calls[0][0], "graphql");
    assert!(gh.calls[1].contains(&"cursor=abc".to_string()));
    let mut gh = fake(vec![Ok(json!({"data":{"repositoryOwner":null}}))]);
    assert_eq!(
        fetch(&mut gh, &g).unwrap().error.as_deref(),
        Some("project_not_found")
    );
}

#[test]
fn roadmap_file_lanes() {
    let text = "# Roadmap\nIntro text\n- [x] Pick a name\n\n## Milestone 1\n- [x] Rooms\n- [/] Asks\n  - [ ] Nested review\n* [ ] Field test\nNot a task\n```\n- [ ] in a fence\n```\n## Empty\n### Milestone 2\n1. [ ] Group rooms\n- [?] odd\n";
    let lanes = file::lanes("g", "File", text);
    let names: Vec<_> = lanes.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["Roadmap", "Milestone 1", "Milestone 2"]);
    assert_eq!(lanes[1].items.len(), 4);
    assert_eq!(lanes[1].items[1].state, State::InProgress);
    assert_eq!(lanes[2].items[0].title, "Group rooms");
    let p = progress(&lanes);
    assert_eq!(p["overall"]["total"], 6);
    assert_eq!(p["overall"]["done"], 2);
}

#[test]
fn views_and_validation() {
    let lane = Lane {
        goal: "g".into(),
        name: "L".into(),
        items: vec![
            issue(&raw(1, "open")).unwrap(),
            issue(&raw(2, "closed")).unwrap(),
        ],
        error: None,
        prs_open: None,
    };
    let k = kanban(std::slice::from_ref(&lane), 50);
    assert_eq!(k["columns"][0]["count"], 1);
    assert_eq!(k["columns"][2]["items"][0]["key"], "#2");
    let a = activity(&[lane], 10);
    assert_eq!(a[0]["event"], "done");
    assert!(valid_repo("moneytosms/pigeon"));
    for bad in ["a", "a/b/c", "../x", "a/..", "-a/b", "a/b c", "a/"] {
        assert!(!valid_repo(bad), "{bad}");
    }
    let mut g = goal(Source::Project {
        owner: "o".into(),
        number: 0,
    });
    assert!(check_goal(&g).is_err());
    g.source = Source::File {
        path: "relative.md".into(),
    };
    assert!(check_goal(&g).is_err());
    let list = Goal {
        id: "l".into(),
        name: "Today".into(),
        source: Source::List {
            items: vec![ListItem {
                id: "i1".into(),
                text: "Write tests".into(),
                state: State::Done,
                updated_at: 5,
            }],
        },
        metrics: vec![],
        guess: None,
    };
    assert!(check_goal(&list).is_ok());
    assert_eq!(list_lane(&list).unwrap().items[0].closed_at, Some(5));
    let json = serde_json::to_value(&list).unwrap();
    assert_eq!(json["source"], "list");
    assert_eq!(serde_json::from_value::<Goal>(json).unwrap(), list);
}
