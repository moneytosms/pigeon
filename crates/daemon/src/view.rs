//! Commands available to a local UI. No lifecycle, command execution,
//! arbitrary transport target or generic daemon forwarding.
pub fn allowed(req: &serde_json::Value) -> bool {
    let keys: &[&str] = match req["op"].as_str() {
        Some("status" | "providers" | "rooms" | "ask_inbox") => &[],
        Some("profile") => &["name"],
        Some("send") => &["text", "room", "target"],
        Some("tail") => &["room", "limit"],
        Some("ask") => &["provider", "project", "question", "request_id"],
        Some("query") => &[
            "provider",
            "project",
            "question",
            "session_id",
            "request_id",
        ],
        Some("sessions") => &["provider", "project"],
        Some("cancel") => &["request_id"],
        Some("invite") => &["name", "room"],
        Some("join") => &["link"],
        Some("approve" | "decline" | "remove") => &["room", "member"],
        Some("ask_settings" | "ask_log") => &["room"],
        Some("ask_binding") => &["room", "provider", "project"],
        Some("ask_trust") => &["room", "member", "enabled"],
        Some("ask_pause") => &["paused"],
        Some("ask_review") => &["request_id", "decision", "text"],
        Some("board" | "board_refresh") => &[],
        // File goals read local paths, so they stay CLI-only.
        Some("board_add") if req["source"].as_str() != Some("file") => &[
            "source",
            "name",
            "repo",
            "milestone",
            "label",
            "owner",
            "number",
        ],
        Some("board_remove") => &["goal"],
        Some("board_item") => &["goal", "text"],
        Some("board_check") => &["goal", "item", "state"],
        Some("board_metrics") => &["goal", "metrics"],
        Some("board_guess") => &["goal", "text"],
        Some("ask_stats") => &[],
        Some("usage") => &["offset", "days", "refresh"],
        // The OTLP receiver and its token stay CLI-only (`usage_otel`).
        Some("usage_set") => &["enabled", "claude", "codex", "limit_alert"],
        Some("agent_board") => &[],
        Some("agent_board_set") => &["enabled", "provider", "every", "instruction", "accept"],
        Some("agent_board_run") => &["force"],
        Some("team_share_view" | "team_board") => &["room"],
        Some("team_share") => &["room", "level", "goals", "summary"],
        Some("team_summary") => &["room", "text"],
        Some("team_summary_review") => &["room", "decision"],
        _ => return false,
    };
    req.as_object().is_some_and(|map| {
        map.iter().all(|(k, v)| {
            (k == "op" || keys.contains(&k.as_str()))
                && match k.as_str() {
                    "limit" => v.as_u64().is_some_and(|n| (1..=100).contains(&n)),
                    "enabled" | "paused" | "claude" | "codex" | "refresh" | "force" => {
                        v.is_boolean()
                    }
                    "every" => v.as_u64().is_some_and(|n| (20..=480).contains(&n)),
                    "accept" => v.as_u64().is_some_and(|n| n <= 1440),
                    "instruction" => v
                        .as_str()
                        .is_some_and(|s| s.chars().count() <= 500 && !s.contains('\0')),
                    "offset" => v.as_i64().is_some_and(|n| n.abs() <= 14 * 3600),
                    "days" => v.as_u64().is_some_and(|n| (1..=30).contains(&n)),
                    "limit_alert" => v.as_u64().is_some_and(|n| (50..=100).contains(&n)),
                    _ => v
                        .as_str()
                        .is_some_and(|s| s.len() <= 8192 && !s.contains('\0')),
                }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn no_command_or_configuration_escape() {
        for request in [
            json!({"op":"stop"}),
            json!({"op":"daemon"}),
            json!({"op":"subscribe"}),
            json!({"op":"send","text":"Hi","kind":"pigeon"}),
            json!({"op":"ask","flags":["--something"]}),
            json!({"op":"ask","executable":"custom"}),
            json!({"op":"profile","name":{"nested":true}}),
            json!({"op":"invite","relay":"https://example.org"}),
            json!({"op":"ask_trust","enabled":"true"}),
            json!({"op":"board_add","source":"file","path":"/etc/passwd"}),
            json!({"op":"board_add","source":"file"}),
            json!({"op":"board_add","source":"list","items":[]}),
            json!({"op":"usage_otel","enabled":true}),
            json!({"op":"usage_set","otel":true}),
            json!({"op":"usage_set","limit_alert":10}),
            json!({"op":"usage","offset":999_999}),
            json!({"op":"usage","days":"7"}),
            json!({"op":"agent_board_set","every":5}),
            json!({"op":"agent_board_set","enabled":"yes"}),
            json!({"op":"agent_board_set","executable":"/bin/sh"}),
            json!({"op":"agent_board_set","instruction":"x".repeat(501)}),
            json!({"op":"agent_board_run","force":1}),
        ] {
            assert!(!allowed(&request));
        }
        assert!(allowed(&json!({"op":"send","text":"Hello","room":"local"})));
        assert!(allowed(&json!({"op":"board"})));
        assert!(allowed(
            &json!({"op":"board_add","source":"milestone","repo":"a/b","milestone":"M1"})
        ));
        assert!(allowed(
            &json!({"op":"board_check","goal":"g","item":"i","state":"done"})
        ));
        assert!(allowed(&json!({"op":"usage","offset":-18000,"days":7})));
        assert!(allowed(
            &json!({"op":"usage_set","enabled":true,"limit_alert":90})
        ));
        assert!(allowed(&json!({"op":"ask_stats"})));
        assert!(allowed(&json!({"op":"agent_board"})));
        assert!(allowed(
            &json!({"op":"agent_board_set","provider":"claude","every":20,"enabled":true,"accept":72})
        ));
        assert!(allowed(&json!({"op":"agent_board_run","force":true})));
        assert!(allowed(
            &json!({"op":"team_share","room":"r","level":"counts","goals":"a,b","summary":"ask"})
        ));
        assert!(allowed(
            &json!({"op":"team_summary_review","room":"r","decision":"approve"})
        ));
        assert!(!allowed(
            &json!({"op":"team_share","room":"r","goals":["a"]})
        ));
        assert!(!allowed(
            &json!({"op":"team_ingest","room":"r","text":"{}"})
        ));
    }
}
