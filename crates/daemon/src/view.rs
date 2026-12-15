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
        // Agent watch: read, rename and forget. Hook reports (`watch_event`)
        // stay on the owner socket so a page can never invent an agent.
        Some("watch") => &[],
        Some("watch_label") => &["key", "scope", "name", "sprite", "color", "task"],
        Some("watch_forget") => &["key"],
        _ => return false,
    };
    req.as_object().is_some_and(|map| {
        map.iter().all(|(k, v)| {
            (k == "op" || keys.contains(&k.as_str()))
                && match k.as_str() {
                    "limit" => v.as_u64().is_some_and(|n| (1..=100).contains(&n)),
                    "enabled" | "paused" => v.is_boolean(),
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
            json!({"op":"watch_event","provider":"claude","session":"s"}),
            json!({"op":"watch_label","key":"k","folder":"/etc"}),
        ] {
            assert!(!allowed(&request));
        }
        assert!(allowed(&json!({"op":"send","text":"Hello","room":"local"})));
        assert!(allowed(&json!({"op":"watch"})));
        assert!(allowed(
            &json!({"op":"watch_label","key":"claude:s","name":"Docs bot","sprite":"owl"})
        ));
        assert!(allowed(&json!({"op":"watch_forget","key":"finished"})));
    }
}
