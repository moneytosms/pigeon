//! Commands available to a local UI. No lifecycle, command execution,
//! arbitrary transport target or generic daemon forwarding.
pub fn allowed(req: &serde_json::Value) -> bool {
    let keys: &[&str] = match req["op"].as_str() {
        Some("status" | "providers" | "rooms" | "ask_inbox") => &[],
        Some("profile") => &["name"],
        Some("send") => &["text", "room", "target", "reply_to"],
        Some("tail") => &["room", "limit"],
        Some("read") => &["room", "through"],
        Some("notify_settings") => &["enabled", "preview", "room", "muted"],
        Some("search") => &["query", "room", "limit"],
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
        Some("invite") => &["name", "room", "expires", "ends"],
        Some("room_rename") => &["room", "name"],
        Some("room_extend") => &["room", "ends"],
        Some("room_end" | "room_leave") => &["room"],
        Some("join") => &["link"],
        Some("approve" | "decline" | "remove") => &["room", "member"],
        Some("ask_settings" | "ask_log" | "ask_clear") => &["room"],
        Some("ask_binding") => &["room", "provider", "project"],
        Some("ask_trust") => &["room", "member", "enabled"],
        Some("ask_pause") => &["paused", "room"],
        Some("ask_review") => &["request_id", "decision", "text"],
        _ => return false,
    };
    req.as_object().is_some_and(|map| {
        map.iter().all(|(k, v)| {
            (k == "op" || keys.contains(&k.as_str()))
                && match k.as_str() {
                    "limit" => v.as_u64().is_some_and(|n| (1..=100).contains(&n)),
                    "enabled" | "paused" | "preview" | "muted" => v.is_boolean(),
                    // Same bounds as pigeon_room_wire::INVITE_{MIN,MAX}_SECS. The
                    // desktop shell compiles this file without that crate.
                    "expires" => v.as_u64().is_some_and(|n| (300..=604_800).contains(&n)),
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
            json!({"op":"invite","expires":"1d"}),
            json!({"op":"invite","expires":60}),
            json!({"op":"invite","expires":8 * 24 * 3600}),
            json!({"op":"room_end","room":"r","ends":"24h"}),
            json!({"op":"room_leave","room":"r","name":"x"}),
            json!({"op":"room_extend","room":"r","ends":7}),
        ] {
            assert!(!allowed(&request));
        }
        assert!(allowed(&json!({"op":"send","text":"Hello","room":"local"})));
        assert!(allowed(&json!({"op":"read","room":"r","through":"m"})));
        assert!(!allowed(&json!({"op":"read","room":"r","seq":0})));
        assert!(allowed(
            &json!({"op":"notify_settings","room":"r","muted":true})
        ));
        assert!(!allowed(&json!({"op":"notify_settings","preview":"yes"})));
        assert!(!allowed(&json!({"op":"notify_settings","sound":"/tmp/x"})));
        assert!(allowed(
            &json!({"op":"search","query":"lunch","room":"r","limit":20})
        ));
        assert!(!allowed(
            &json!({"op":"search","query":"lunch","target":"m"})
        ));
        assert!(!allowed(&json!({"op":"search","query":["lunch"]})));
        assert!(allowed(
            &json!({"op":"invite","name":"Sprint","expires":1800})
        ));
        assert!(allowed(&json!({"op":"ask_pause","room":"r","paused":true})));
        assert!(allowed(&json!({"op":"ask_clear","room":"r"})));
        assert!(!allowed(
            &json!({"op":"ask_clear","room":"r","paused":true})
        ));
        assert!(!allowed(
            &json!({"op":"ask_pause","room":"r","paused":"true"})
        ));
        for op in [
            json!({"op":"invite","name":"Team","ends":"48h"}),
            json!({"op":"room_rename","room":"r","name":"Release"}),
            json!({"op":"room_extend","room":"r","ends":"7d"}),
            json!({"op":"room_end","room":"r"}),
            json!({"op":"room_leave","room":"r"}),
        ] {
            assert!(allowed(&op), "{op}");
        }
        assert!(allowed(
            &json!({"op":"send","text":"Same","room":"r","reply_to":"q"})
        ));
        assert!(!allowed(&json!({"op":"tail","room":"r","reply_to":"q"})));
    }
}
