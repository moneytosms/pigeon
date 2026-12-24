//! Commands available to a local UI. No lifecycle, command execution,
//! arbitrary transport target or generic daemon forwarding.
pub fn allowed(req: &serde_json::Value) -> bool {
    let keys: &[&str] = match req["op"].as_str() {
        Some("status" | "providers" | "rooms" | "ask_inbox") => &[],
        Some("profile") => &["name"],
        Some("send") => &["text", "room", "target", "reply_to", "channel"],
        Some("tail") => &["room", "limit", "channel"],
        Some("read") => &["room", "through"],
        Some("notify_settings") => &["enabled", "preview", "room", "muted", "agents", "sound"],
        Some("presence") => &["mode", "status"],
        Some("search") => &["query", "room", "limit"],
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
        Some("channel_mute" | "channel_unmute") => &["room", "channel"],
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
        Some("ask_binding") => &["room", "provider", "project", "projects"],
        Some("project_save") => &["name", "previous", "folders", "confirm_rooms"],
        Some("project_remove") => &["name"],
        Some("ask_profile_set") => &["room", "prompt", "model", "effort", "summary", "verbosity"],
        Some("ask_trust") => &["room", "member", "enabled"],
        Some("ask_pause") => &["paused", "room"],
        Some("ask_review") => &["request_id", "decision", "text"],
        // Agent watch: read, rename and forget. Hook reports (`watch_event`)
        // stay on the owner socket so a page can never invent an agent.
        Some("watch") => &[],
        Some("watch_label") => &[
            "key", "scope", "name", "sprite", "color", "task", "pinned", "tags",
        ],
        Some("watch_forget") => &["key"],
        // Pause, stop or message one of your own agents, and peek at its last
        // reply. Only agents whose hook runs in control mode accept these.
        Some("watch_control") => &["key", "action", "text", "id"],
        Some("watch_peek" | "watch_focus") => &["key"],
        // Files changed in an agent's folder and one patch, read-only.
        Some("watch_changes") => &["key"],
        Some("watch_diff") => &["key", "file"],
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
        Some("board_rename") => &["goal", "item", "text"],
        Some("board_metrics") => &["goal", "metrics"],
        Some("board_guess") => &["goal", "text"],
        Some("ask_stats") => &[],
        Some("usage") => &["offset", "days", "refresh", "quotas", "range", "provider"],
        // The OTLP receiver and its token stay CLI-only (`usage_otel`).
        Some("usage_set") => &[
            "enabled",
            "claude",
            "codex",
            "antigravity",
            "opencode",
            "limit_alert",
        ],
        Some("agent_board") => &[],
        Some("agent_board_set") => &[
            "enabled",
            "provider",
            "every",
            "instruction",
            "accept",
            "unattended",
        ],
        Some("agent_board_run") => &["force"],
        Some("team_share_view" | "team_board") => &["room"],
        Some("team_share") => &["room", "level", "goals", "summary"],
        Some("team_summary") => &["room", "text"],
        Some("team_summary_review") => &["room", "decision"],
        Some("autonomy_get") => &["room"],
        Some("autonomy_set") => &["room", "level", "rules"],
        Some("autonomy_provider") => &["provider", "enabled", "accept"],
        _ => return false,
    };
    req.as_object().is_some_and(|map| {
        map.iter().all(|(k, v)| {
            (k == "op" || keys.contains(&k.as_str()))
                && match k.as_str() {
                    "projects" | "folders" => v.as_array().is_some_and(|a| {
                        (k == "projects" || !a.is_empty())
                            && a.len() <= 8
                            && a.iter().all(|s| {
                                s.as_str().is_some_and(|t| {
                                    !t.is_empty() && t.len() <= 4096 && !t.contains('\0')
                                })
                            })
                    }),
                    "confirm_rooms" => v.as_u64().is_some_and(|n| n <= 64),
                    "limit" => v.as_u64().is_some_and(|n| (1..=100).contains(&n)),
                    "enabled" | "paused" | "claude" | "codex" | "antigravity" | "opencode"
                    | "refresh" | "quotas" | "force" | "preview" | "muted" | "archived"
                    | "unattended" | "agents" | "sound" | "pinned" => v.is_boolean(),
                    "tags" => v.as_array().is_some_and(|a| {
                        a.len() <= 6
                            && a.iter().all(|t| {
                                t.as_str()
                                    .is_some_and(|t| t.chars().count() <= 24 && !t.contains('\0'))
                            })
                    }),
                    "every" => v.as_u64().is_some_and(|n| (20..=480).contains(&n)),
                    // The autonomy clearance confirms with a boolean; the agent
                    // board confirms with the shown runs per day.
                    "accept" if req["op"].as_str() == Some("autonomy_provider") => v.is_boolean(),
                    "accept" => v.as_u64().is_some_and(|n| n <= 1440),
                    "instruction" => v
                        .as_str()
                        .is_some_and(|s| s.chars().count() <= 500 && !s.contains('\0')),
                    "offset" => v.as_i64().is_some_and(|n| n.abs() <= 14 * 3600),
                    "days" => v.as_u64().is_some_and(|n| (1..=30).contains(&n)),
                    "limit_alert" => v.as_u64().is_some_and(|n| (50..=100).contains(&n)),
                    // Same bounds as pigeon_room_wire::INVITE_{MIN,MAX}_SECS. The
                    // desktop shell compiles this file without that crate.
                    "expires" => v.as_u64().is_some_and(|n| (300..=604_800).contains(&n)),
                    "position" => v.as_u64().is_some_and(|n| (1..=32).contains(&n)),
                    "id" => v.as_u64().is_some(),
                    "action" => v.as_str().is_some_and(|a| {
                        [
                            "pause", "resume", "stop", "message", "cancel", "allow", "deny",
                        ]
                        .contains(&a)
                    }),
                    // Typed and bounded again by the daemon's rule parser.
                    "rules" => {
                        v.is_array() && serde_json::to_string(v).is_ok_and(|s| s.len() <= 8192)
                    }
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
        assert!(allowed(
            &json!({"op":"ask_profile_set","room":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","prompt":"Be concise","model":"gpt-5-codex","effort":"high"})
        ));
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
            json!({"op":"watch_poll","provider":"claude","session":"s"}),
            json!({"op":"watch_control","key":"claude:s","action":"run","text":"ls"}),
            json!({"op":"watch_control","key":"claude:s","action":"cancel","id":"1"}),
            json!({"op":"watch_peek","key":"claude:s","path":"/etc/passwd"}),
            json!({"op":"invite","expires":"1d"}),
            json!({"op":"invite","expires":60}),
            json!({"op":"invite","expires":8 * 24 * 3600}),
            json!({"op":"room_end","room":"r","ends":"24h"}),
            json!({"op":"room_leave","room":"r","name":"x"}),
            json!({"op":"room_extend","room":"r","ends":7}),
            json!({"op":"channel_archive","room":"r","channel":"c","archived":"yes"}),
            json!({"op":"channel_move","room":"r","channel":"c","position":"1"}),
            json!({"op":"channel_create","room":"r","name":"n","id":"chosen"}),
            json!({"op":"channel_topic","room":"r","channel":"c","prompt":"x"}),
            json!({"op":"pin","room":"r","message":{"id":"m"}}),
            json!({"op":"channel_mute","room":"r","channel":"c","muted":true}),
            json!({"op":"channel_unmute","room":"r","channel":{"id":"c"}}),
            json!({"op":"board_add","source":"file","path":"/etc/passwd"}),
            json!({"op":"board_add","source":"file"}),
            json!({"op":"board_add","source":"list","items":[]}),
            json!({"op":"usage_otel","enabled":true}),
            json!({"op":"usage_set","otel":true}),
            json!({"op":"usage_set","limit_alert":10}),
            json!({"op":"usage","offset":999_999}),
            json!({"op":"usage","days":"7"}),
            json!({"op":"usage","quotas":"yes"}),
            json!({"op":"agent_board_set","every":5}),
            json!({"op":"agent_board_set","enabled":"yes"}),
            json!({"op":"agent_board_set","executable":"/bin/sh"}),
            json!({"op":"agent_board_set","instruction":"x".repeat(501)}),
            json!({"op":"agent_board_run","force":1}),
        ] {
            assert!(!allowed(&request));
        }
        assert!(allowed(&json!({"op":"send","text":"Hello","room":"local"})));
        assert!(allowed(&json!({"op":"watch"})));
        assert!(allowed(
            &json!({"op":"watch_label","key":"claude:s","name":"Docs bot","sprite":"owl"})
        ));
        assert!(allowed(&json!({"op":"watch_forget","key":"finished"})));
        assert!(allowed(
            &json!({"op":"watch_label","key":"claude:s","pinned":true,"tags":["release"]})
        ));
        assert!(!allowed(
            &json!({"op":"watch_label","key":"claude:s","pinned":"yes"})
        ));
        assert!(!allowed(
            &json!({"op":"watch_label","key":"claude:s","tags":"release"})
        ));
        assert!(!allowed(
            &json!({"op":"watch_label","key":"claude:s","tags":["a","b","c","d","e","f","g"]})
        ));
        assert!(allowed(
            &json!({"op":"watch_control","key":"claude:s","action":"message","text":"Use staging"})
        ));
        assert!(allowed(
            &json!({"op":"watch_control","key":"claude:s","action":"allow","id":3})
        ));
        assert!(allowed(&json!({"op":"watch_focus","key":"claude:s"})));
        assert!(!allowed(
            &json!({"op":"watch_focus","key":"claude:s","bin":"/bin/sh"})
        ));
        assert!(allowed(&json!({"op":"watch_peek","key":"claude:s"})));
        assert!(allowed(
            &json!({"op":"watch_diff","key":"claude:s","file":"src/a.rs"})
        ));
        assert!(!allowed(
            &json!({"op":"watch_changes","key":"claude:s","folder":"/etc"})
        ));
        assert!(allowed(&json!({"op":"read","room":"r","through":"m"})));
        assert!(!allowed(&json!({"op":"read","room":"r","seq":0})));
        assert!(allowed(
            &json!({"op":"notify_settings","room":"r","muted":true})
        ));
        assert!(!allowed(&json!({"op":"notify_settings","preview":"yes"})));
        assert!(!allowed(&json!({"op":"notify_settings","sound":"/tmp/x"})));
        assert!(allowed(
            &json!({"op":"notify_settings","agents":false,"sound":true})
        ));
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
        assert!(allowed(
            &json!({"op":"channel_move","room":"r","channel":"c","position":2})
        ));
        assert!(allowed(
            &json!({"op":"send","text":"Hi","room":"r","channel":"frontend"})
        ));
        assert!(allowed(
            &json!({"op":"channel_topic","room":"r","channel":"c","owners":"Ada"})
        ));
        assert!(allowed(
            &json!({"op":"channel_mute","room":"r","channel":"#frontend"})
        ));
        assert!(allowed(
            &json!({"op":"channel_unmute","room":"r","channel":"c"})
        ));
        assert!(allowed(&json!({"op":"board"})));
        assert!(allowed(
            &json!({"op":"board_add","source":"milestone","repo":"a/b","milestone":"M1"})
        ));
        assert!(allowed(
            &json!({"op":"board_check","goal":"g","item":"i","state":"done"})
        ));
        assert!(allowed(
            &json!({"op":"board_rename","goal":"g","item":"i","text":"Ship it"})
        ));
        assert!(allowed(
            &json!({"op":"usage","offset":-18000,"days":7,"quotas":true})
        ));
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
        assert!(allowed(
            &json!({"op":"autonomy_set","room":"r","rules":[{"effect":"allow"}]})
        ));
        assert!(!allowed(
            &json!({"op":"autonomy_set","room":"r","rules":"[]"})
        ));
        assert!(!allowed(
            &json!({"op":"autonomy_provider","provider":"codex","enabled":true,"accept":"yes"})
        ));
        assert!(!allowed(
            &json!({"op":"autonomy_set","room":"r","cleared":{"codex":"1"}})
        ));
        assert!(allowed(
            &json!({"op":"autonomy_provider","provider":"codex","enabled":true,"accept":true})
        ));
        assert!(!allowed(
            &json!({"op":"autonomy_provider","provider":"codex","enabled":true,"accept":72})
        ));
        assert!(!allowed(
            &json!({"op":"agent_board_set","enabled":true,"accept":true})
        ));
    }
}
