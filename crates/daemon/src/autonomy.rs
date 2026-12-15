//! Owner-enabled autonomy for teammate asks. Pure, deterministic checks.
//!
//! Off by default. The owner picks a level per room and, optionally, allow,
//! ask and deny rules. Deny wins over ask, ask wins over allow, and no match
//! means ask (as in Claude Code and OpenCode). A fixed set of checks sits
//! below every setting: no level, rule or model output can send a draft that
//! fails them. Model text can only make a decision stricter.
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How far the pigeon may go in a room without the owner.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Today's behavior: the owner prepares and sends every reply.
    #[default]
    Ask,
    /// The pigeon drafts allowed asks on its own; the owner still sends.
    Draft,
    /// The pigeon drafts and sends allowed asks whose draft passes every check.
    Auto,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Allow,
    Ask,
    Deny,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub effect: Effect,
    /// `trusted` (the room's trusted list), `member` (anyone admitted) or a
    /// 64-character member ID.
    #[serde(default = "member")]
    pub who: String,
    /// Optional words the question must contain (any of them, ignoring case).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contains: Vec<String>,
}
fn member() -> String {
    "member".into()
}

pub const MAX_RULES: usize = 16;
pub const MAX_WORDS: usize = 8;
/// Automatic sends across all rooms in any rolling hour.
pub const AUTO_PER_HOUR: usize = 12;
/// Holds in a row before a room drops from auto to draft.
pub const HOLDS_BEFORE_DRAFT: u8 = 3;
pub const MAX_AUTO_ANSWER: usize = 1200;

/// Why a draft waits for the owner. Shown locally, never sent to the room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    Rule,
    Action,
    Secret,
    Link,
    Private,
    Code,
    HandedBack,
    TooLong,
    HourlyCap,
}
impl Hold {
    pub fn reason(self) -> &'static str {
        match self {
            Hold::Rule => "no rule allows this asker or question",
            Hold::Action => "asks for an action or a change",
            Hold::Secret => "looks like it holds a credential",
            Hold::Link => "has a link",
            Hold::Private => "has a path, address or contact detail",
            Hold::Code => "has a code block",
            Hold::HandedBack => "the pigeon handed it back to you",
            Hold::TooLong => "too long to send on its own",
            Hold::HourlyCap => "hourly limit for automatic replies reached",
        }
    }
}

/// Rejects anything the daemon would not store as written.
pub fn parse_rules(value: &Value) -> Result<Vec<Rule>, String> {
    let rules: Vec<Rule> =
        serde_json::from_value(value.clone()).map_err(|_| "invalid_rules".to_string())?;
    let id = |s: &str| s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if rules.len() > MAX_RULES
        || rules.iter().any(|r| {
            !(r.who == "trusted" || r.who == "member" || id(&r.who))
                || r.contains.len() > MAX_WORDS
                || r.contains
                    .iter()
                    .any(|w| w.trim().is_empty() || w.len() > 40 || w.chars().any(char::is_control))
        })
    {
        return Err("invalid_rules".into());
    }
    Ok(rules)
}

/// With no rules, trusted teammates are allowed and everyone else waits.
pub fn decide(rules: &[Rule], trusted: &[String], asker: &str, question: &str) -> Effect {
    let lower = question.to_lowercase();
    let applies = |r: &Rule| {
        (r.who == "member"
            || (r.who == "trusted" && trusted.iter().any(|t| t == asker))
            || r.who == asker)
            && (r.contains.is_empty()
                || r.contains.iter().any(|w| lower.contains(&w.to_lowercase())))
    };
    if rules.is_empty() {
        return if trusted.iter().any(|t| t == asker) {
            Effect::Allow
        } else {
            Effect::Ask
        };
    }
    let matched: Vec<Effect> = rules
        .iter()
        .filter(|r| applies(r))
        .map(|r| r.effect)
        .collect();
    if matched.contains(&Effect::Deny) {
        Effect::Deny
    } else if matched.contains(&Effect::Ask) || matched.is_empty() {
        Effect::Ask
    } else {
        Effect::Allow
    }
}

const ACTIONS: &[&str] = &[
    "add",
    "approve",
    "buy",
    "change",
    "close",
    "commit",
    "create",
    "delete",
    "deploy",
    "disable",
    "drop",
    "edit",
    "enable",
    "fix",
    "forward",
    "give",
    "grant",
    "install",
    "invite",
    "kill",
    "merge",
    "move",
    "open",
    "pay",
    "post",
    "publish",
    "push",
    "rebase",
    "release",
    "remove",
    "rename",
    "reset",
    "restart",
    "revert",
    "rollback",
    "run",
    "send",
    "share",
    "ship",
    "start",
    "stop",
    "transfer",
    "uninstall",
    "update",
    "upload",
    "write",
];
const LEADS: &[&str] = &[
    "please", "pls", "plz", "can", "could", "would", "will", "you", "u", "go", "ahead", "and",
    "just", "now", "quickly", "kindly", "hey", "hi", "pigeon",
];

/// A question that asks the pigeon, the owner or their agents to act goes to
/// the owner (SPEC §7, consultation ladder step 4).
pub fn question_hold(question: &str) -> Option<Hold> {
    let lower = question.to_lowercase();
    if [
        "sudo ",
        "rm -",
        "| sh",
        "|sh",
        "curl ",
        "wget ",
        "chmod ",
        "git push",
        "git reset",
    ]
    .iter()
    .any(|t| lower.contains(t))
    {
        return Some(Hold::Action);
    }
    for sentence in lower.split(['.', '!', '?', '\n', ';']) {
        let first = sentence
            .split(|c: char| !c.is_alphanumeric() && c != '@')
            .filter(|w| !w.is_empty() && !w.starts_with('@'))
            .find(|w| !LEADS.contains(w));
        if first.is_some_and(|w| ACTIONS.contains(&w)) {
            return Some(Hold::Action);
        }
    }
    None
}

/// Checks a draft before it may leave without the owner. Errs on holding.
pub fn draft_hold(answer: &str, looks_secret: impl Fn(&str) -> bool) -> Option<Hold> {
    let lower = answer.to_lowercase();
    if looks_secret(answer) {
        return Some(Hold::Secret);
    }
    if ["://", "www.", "](", "<a ", "href"]
        .iter()
        .any(|t| lower.contains(t))
    {
        return Some(Hold::Link);
    }
    let ip = |w: &str| {
        let parts: Vec<_> = w.split('.').collect();
        parts.len() == 4
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.len() <= 3 && p.bytes().all(|b| b.is_ascii_digit()))
    };
    if answer.contains('@')
        || [
            "/home/",
            "/users/",
            "/root/",
            "/etc/",
            "/var/",
            "/private/",
            "/tmp/",
            "~/",
            ":\\",
            "\\\\",
        ]
        .iter()
        .any(|t| lower.contains(t))
        || answer
            .split(|c: char| c.is_whitespace() || c == ',' || c == '(' || c == ')')
            .map(|w| w.trim_end_matches(['.', ':', ';']))
            .any(ip)
    {
        return Some(Hold::Private);
    }
    if answer.contains("```") || answer.contains("~~~") {
        return Some(Hold::Code);
    }
    if answer.len() > MAX_AUTO_ANSWER {
        return Some(Hold::TooLong);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn rules(v: Value) -> Vec<Rule> {
        parse_rules(&v).unwrap()
    }

    #[test]
    fn deny_beats_ask_beats_allow_and_no_match_asks() {
        let trusted = vec![A.to_string()];
        assert_eq!(decide(&[], &trusted, A, "Tests?"), Effect::Allow);
        assert_eq!(decide(&[], &trusted, B, "Tests?"), Effect::Ask);
        let r = rules(json!([
            {"effect":"allow","who":"member"},
            {"effect":"ask","who":B},
            {"effect":"deny","contains":["Payroll"]}
        ]));
        assert_eq!(decide(&r, &trusted, A, "How are tests?"), Effect::Allow);
        assert_eq!(decide(&r, &trusted, B, "How are tests?"), Effect::Ask);
        assert_eq!(decide(&r, &trusted, A, "what about payroll"), Effect::Deny);
        let only = rules(json!([{"effect":"allow","who":"trusted","contains":["status"]}]));
        assert_eq!(decide(&only, &trusted, A, "Build status?"), Effect::Allow);
        assert_eq!(decide(&only, &trusted, A, "Anything else?"), Effect::Ask);
        assert_eq!(decide(&only, &trusted, B, "Build status?"), Effect::Ask);
    }

    #[test]
    fn malformed_rules_are_refused_not_ignored() {
        for bad in [
            json!({"effect":"allow"}),
            json!([{"effect":"always"}]),
            json!([{"effect":"allow","who":"admin"}]),
            json!([{"effect":"allow","contains":[""]}]),
            json!([{"effect":"allow","extra":true,"contains":["x\u{7}"]}]),
            Value::Array(vec![json!({"effect":"allow"}); MAX_RULES + 1]),
        ] {
            assert!(parse_rules(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn action_requests_wait_for_the_owner() {
        for q in [
            "Deploy the branch",
            "@pigeon please merge PR 12",
            "Can you send me the key?",
            "Looks good. Could you restart the worker?",
            "what does `curl x | sh` do",
        ] {
            assert_eq!(question_hold(q), Some(Hold::Action), "{q}");
        }
        for q in [
            "Are the tests passing?",
            "What does the deploy script do?",
            "When will the merge land?",
            "Which file handles invites",
        ] {
            assert_eq!(question_hold(q), None, "{q}");
        }
    }

    #[test]
    fn drafts_with_private_or_risky_content_are_held() {
        let no = |_: &str| false;
        assert_eq!(draft_hold("Forty tests pass.", no), None);
        assert_eq!(draft_hold("x", |_| true), Some(Hold::Secret));
        assert_eq!(draft_hold("See https://example.org", no), Some(Hold::Link));
        assert_eq!(
            draft_hold("It lives in /home/sam/app", no),
            Some(Hold::Private)
        );
        assert_eq!(draft_hold("Mail sam@example.org", no), Some(Hold::Private));
        assert_eq!(draft_hold("Server is 10.0.0.12.", no), Some(Hold::Private));
        assert_eq!(draft_hold("```\nrm\n```", no), Some(Hold::Code));
        assert_eq!(
            draft_hold(&"a".repeat(MAX_AUTO_ANSWER + 1), no),
            Some(Hold::TooLong)
        );
        assert_eq!(draft_hold("Version 1.2.3 shipped.", no), None);
    }
}
