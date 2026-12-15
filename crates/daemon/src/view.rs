//! Commands available to a local UI. No lifecycle, command execution,
//! arbitrary transport target or generic daemon forwarding.
pub fn allowed(req: &serde_json::Value) -> bool {
    let keys: &[&str] = match req["op"].as_str() {
        Some("status" | "providers" | "rooms" | "ask_inbox") => &[],
        Some("profile") => &["name"],
        Some("send") => &["text", "room", "target", "channel"],
        Some("tail") => &["room", "limit", "channel"],
        Some("channels") => &["room"],
        Some("channel_create") => &["room", "name", "category"],
        Some("channel_rename") => &["room", "channel", "name"],
        Some("channel_archive") => &["room", "channel", "archived"],
        Some("channel_move") => &["room", "channel", "position", "category"],
        Some("channel_topic") => &[
            "room",
            "channel",
            "topic",
            "purpose",
            "repository",
            "workstream",
            "conventions",
            "owners",
        ],
        Some("pin" | "unpin") => &["room", "channel", "message"],
        Some("pins") => &["room", "channel"],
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
        _ => return false,
    };
    req.as_object().is_some_and(|map| {
        map.iter().all(|(k, v)| {
            (k == "op" || keys.contains(&k.as_str()))
                && match k.as_str() {
                    "limit" => v.as_u64().is_some_and(|n| (1..=100).contains(&n)),
                    "enabled" | "paused" | "archived" => v.is_boolean(),
                    "position" => v.as_u64().is_some_and(|n| (1..=32).contains(&n)),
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
            json!({"op":"channel_archive","room":"r","channel":"c","archived":"yes"}),
            json!({"op":"channel_move","room":"r","channel":"c","position":"1"}),
            json!({"op":"channel_create","room":"r","name":"n","id":"chosen"}),
            json!({"op":"channel_topic","room":"r","channel":"c","prompt":"x"}),
            json!({"op":"pin","room":"r","message":{"id":"m"}}),
        ] {
            assert!(!allowed(&request));
        }
        assert!(allowed(&json!({"op":"send","text":"Hello","room":"local"})));
        assert!(allowed(
            &json!({"op":"channel_move","room":"r","channel":"c","position":2})
        ));
        assert!(allowed(
            &json!({"op":"send","text":"Hi","room":"r","channel":"frontend"})
        ));
        assert!(allowed(
            &json!({"op":"channel_topic","room":"r","channel":"c","owners":"Ada"})
        ));
    }
}
