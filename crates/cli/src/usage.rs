//! `pigeon usage`: token use, estimated cost, limits and teammate ask stats.
use super::commands::{clean, ensure};
use pigeon_daemon::ipc;
use serde_json::{Value, json};
use std::process::Command;

pub const HELP: &str = r#"pigeon usage                       Today, this week, limits and alerts
pigeon usage on|off                Read local agent logs (off by default)
pigeon usage claude on|off         Include Claude Code
pigeon usage codex on|off          Include Codex
pigeon usage antigravity on|off    Include Antigravity
pigeon usage opencode on|off       Include OpenCode
pigeon usage alert PERCENT         Warn when a limit window passes PERCENT (50 to 100)
pigeon usage otel on|off [--port N] [--new-token]
                                   Local receiver for Claude Code's own metrics

Pigeon reads token counts, model names and times from the logs already on
this machine. It calls no model and sends nothing anywhere. Costs are an
estimate at API list prices; subscription plans are not billed per token."#;

#[derive(Debug, PartialEq)]
pub enum Usage {
    Help,
    Show,
    Set(Value),
    Otel(Value),
}

fn switch(word: Option<&str>) -> Result<bool, &'static str> {
    match word {
        Some("on") => Ok(true),
        Some("off") => Ok(false),
        _ => Err("expected on or off"),
    }
}

pub fn parse(args: &[String]) -> Result<Usage, &'static str> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    if words.iter().any(|w| matches!(*w, "--help" | "-h")) {
        return Ok(Usage::Help);
    }
    Ok(match words.as_slice() {
        [] => Usage::Show,
        [w @ ("on" | "off")] => Usage::Set(json!({"enabled":switch(Some(w))?})),
        [which @ ("claude" | "codex" | "antigravity" | "opencode"), w] => {
            Usage::Set(json!({ *which: switch(Some(w))? }))
        }
        ["alert", n] => Usage::Set(json!({"limit_alert":
            n.parse::<u64>().ok().filter(|n| (50..=100).contains(n)).ok_or("alert takes 50 to 100")?})),
        ["otel", w, rest @ ..] => {
            let mut req = json!({"enabled":switch(Some(w))?});
            let mut iter = rest.iter();
            while let Some(arg) = iter.next() {
                match *arg {
                    "--port" => {
                        req["port"] = json!(
                            iter.next()
                                .and_then(|p| p.parse::<u16>().ok())
                                .filter(|p| *p >= 1024)
                                .ok_or("--port takes 1024 to 65535")?
                        )
                    }
                    "--new-token" => req["new_token"] = json!(true),
                    _ => return Err("unknown option"),
                }
            }
            Usage::Otel(req)
        }
        _ => return Err("unknown usage command; see pigeon usage --help"),
    })
}

/// Seconds east of UTC from `date +%z`, or 0 when unknown.
pub fn local_offset() -> i64 {
    ["/bin/date", "/usr/bin/date"]
        .iter()
        .find_map(|exe| Command::new(exe).arg("+%z").output().ok())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| {
            let s = s.trim();
            let sign = match s.get(..1)? {
                "+" => 1,
                "-" => -1,
                _ => return None,
            };
            let h: i64 = s.get(1..3)?.parse().ok()?;
            let m: i64 = s.get(3..5)?.parse().ok()?;
            Some(sign * (h * 3600 + m * 60))
        })
        .filter(|o| o.abs() <= 14 * 3600)
        .unwrap_or(0)
}

pub fn run(action: Usage) -> Result<Value, String> {
    if action == Usage::Help {
        return Ok(json!({"help":HELP}));
    }
    ensure()?;
    match action {
        Usage::Help => unreachable!(),
        Usage::Show => ipc::request(&json!({"op":"usage","offset":local_offset(),"days":7})),
        Usage::Set(mut req) => {
            req["op"] = json!("usage_set");
            ipc::request(&req)?;
            ipc::request(&json!({"op":"usage","offset":local_offset(),"days":7}))
        }
        Usage::Otel(mut req) => {
            req["op"] = json!("usage_otel");
            ipc::request(&req)
        }
    }
}

fn tokens(n: u64) -> String {
    match n {
        n if n >= 1_000_000_000 => format!("{:.1}B", n as f64 / 1e9),
        n if n >= 1_000_000 => format!("{:.1}M", n as f64 / 1e6),
        n if n >= 1_000 => format!("{:.1}K", n as f64 / 1e3),
        n => n.to_string(),
    }
}

fn total_tokens(t: &Value) -> u64 {
    ["input", "output", "cache_read", "cache_5m", "cache_1h"]
        .iter()
        .filter_map(|k| t["tokens"][k].as_u64())
        .sum()
}

fn money(v: &Value) -> String {
    format!("${:.2}", v.as_f64().unwrap_or(0.0))
}

pub fn render(view: &Value) -> String {
    let mut out = String::new();
    let mut line = |s: String| {
        out.push_str(&s);
        out.push('\n');
    };
    if let Some(env) = view["env"].as_object() {
        line("Claude Code metrics receiver is on. Add these to the shell or settings that start Claude Code:".into());
        for (k, v) in env {
            line(format!(
                "  export {k}=\"{}\"",
                clean(v.as_str().unwrap_or(""))
            ));
        }
        line("Keep the token private; anyone with it can add numbers to your view.".into());
        return out;
    }
    if view["enabled"] == false && view.get("settings").is_none() {
        line("Claude Code metrics receiver is off.".into());
        return out;
    }
    if view["enabled"] == false {
        line("Usage is off. Turn it on with: pigeon usage on".into());
        return out;
    }
    let s = |v: &Value| clean(v.as_str().unwrap_or(""));
    for (label, t) in [("Today", &view["today"]), ("Last 7 days", &view["week"])] {
        let mut text = format!(
            "{label}: {} tokens in {} calls, about {} at API prices",
            tokens(total_tokens(t)),
            t["calls"].as_u64().unwrap_or(0),
            money(&t["cost"])
        );
        if t["unpriced"].as_u64().unwrap_or(0) > 0 {
            text.push_str(&format!(
                " (+{} tokens without a price)",
                tokens(t["unpriced"].as_u64().unwrap_or(0))
            ));
        }
        line(text);
    }
    let b = &view["block"];
    if b["active"] == true {
        line(format!(
            "Current 5-hour block: {} so far, about {}/hour, {} if this pace holds",
            money(&b["cost"]),
            money(&b["cost_per_hour"]),
            money(&b["projected_cost"])
        ));
    }
    for l in view["limits"].as_array().into_iter().flatten() {
        let window = l["window_minutes"].as_u64().unwrap_or(0);
        let name = if window >= 7 * 24 * 60 {
            "weekly".to_string()
        } else {
            format!("{}h", window / 60)
        };
        line(format!(
            "{} {name} limit: {:.0}% used, {:.0}% of the window gone ({})",
            s(&l["provider"]),
            l["used_percent"].as_f64().unwrap_or(0.0),
            l["elapsed_percent"].as_f64().unwrap_or(0.0),
            s(&l["pace"])
        ));
    }
    let models = view["models"].as_array().into_iter().flatten().take(5);
    for m in models {
        let cost = if m["priced"] == false {
            "no price".to_string()
        } else {
            money(&m["cost"])
        };
        line(format!(
            "  {}: {} tokens, {cost}",
            s(&m["model"]),
            tokens(total_tokens(m))
        ));
    }
    let a = &view["asks"];
    if a["asked"].as_u64().unwrap_or(0) > 0 {
        line(format!(
            "Teammate asks, 7 days: {} asked, {} sent ({} automatic), {} declined, {} failed",
            a["asked"], a["sent"], a["automatic"], a["declined"], a["failed"]
        ));
    }
    for alert in view["alerts"].as_array().into_iter().flatten() {
        line(match alert["kind"].as_str() {
            Some("limit") => format!(
                "! {} limit at {:.0}%",
                s(&alert["provider"]),
                alert["used_percent"].as_f64().unwrap_or(0.0)
            ),
            Some("cost_spike") => format!(
                "! Today {} is over twice the 7-day average of {}",
                money(&alert["today"]),
                money(&alert["baseline"])
            ),
            Some("context") => format!(
                "! A {} session is {:.0}% through its context window",
                s(&alert["provider"]),
                alert["fill_percent"].as_f64().unwrap_or(0.0)
            ),
            _ => continue,
        });
    }
    if a["alert"] == true {
        line(format!(
            "! {:.0}% of recent teammate asks failed",
            a["failure_percent"].as_f64().unwrap_or(0.0)
        ));
    }
    if view["truncated"] == true {
        line("Only the most recent log files were read.".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn parses_commands() {
        assert_eq!(parse(&args("")).unwrap(), Usage::Show);
        assert_eq!(
            parse(&args("on")).unwrap(),
            Usage::Set(json!({"enabled":true}))
        );
        assert_eq!(
            parse(&args("codex off")).unwrap(),
            Usage::Set(json!({"codex":false}))
        );
        assert_eq!(
            parse(&args("otel on --port 5000")).unwrap(),
            Usage::Otel(json!({"enabled":true,"port":5000}))
        );
        assert!(parse(&args("alert 10")).is_err());
        assert!(parse(&args("otel on --port 80")).is_err());
        assert_eq!(parse(&args("otel --help")).unwrap(), Usage::Help);
    }

    #[test]
    fn renders_summary() {
        let view = json!({
            "enabled":true,"settings":{},
            "today":{"calls":3,"tokens":{"input":1500,"output":500},"cost":0.42,"unpriced":0},
            "week":{"calls":9,"tokens":{"input":2_500_000},"cost":12.5,"unpriced":1200},
            "block":{"active":true,"cost":1.0,"cost_per_hour":0.5,"projected_cost":2.5},
            "limits":[{"provider":"codex","window_minutes":300,"used_percent":91.0,"elapsed_percent":40.0,"pace":"ahead"}],
            "models":[],"alerts":[{"kind":"cost_spike","today":9.0,"baseline":2.0}],
            "asks":{"asked":2,"sent":1,"automatic":1,"declined":0,"failed":1,"alert":false},
        });
        let text = render(&view);
        assert!(text.contains("Today: 2.0K tokens in 3 calls, about $0.42"));
        assert!(text.contains("1.2K tokens without a price"));
        assert!(text.contains("codex 5h limit: 91% used"));
        assert!(text.contains("over twice"));
        assert!(text.contains("Teammate asks"));
        assert!(text.contains("about $0.50/hour, $2.50 if"));
        assert!(render(&json!({"enabled":false,"settings":{}})).contains("pigeon usage on"));
    }
}
