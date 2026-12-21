use super::*;
use serde_json::json;

fn claude(event: &str, extra: Value) -> Report {
    let mut v = json!({"session_id":"s1","cwd":"/work/sva","hook_event_name":event});
    if let (Value::Object(m), Value::Object(e)) = (&mut v, extra) {
        m.extend(e);
    }
    hook::claude("claude", &v).expect("report")
}

fn agent<'a>(view: &'a Value, key: &str) -> &'a Value {
    view["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["key"] == key)
        .unwrap()
}

#[test]
fn claude_hooks_drive_state_and_keep_no_content() {
    let mut w = Watch::default();
    w.ingest(&claude("SessionStart", json!({})), 100);
    w.ingest(
        &claude(
            "UserPromptSubmit",
            json!({"prompt":"deploy with key sk-SECRET"}),
        ),
        101,
    );
    w.ingest(
        &claude(
            "PreToolUse",
            json!({"tool_name":"Bash","tool_input":{"command":"curl -H 'token: SECRET' x"}}),
        ),
        102,
    );
    w.ingest(
        &claude(
            "PreToolUse",
            json!({"tool_name":"Edit","tool_input":{"file_path":"/work/sva/src/main.rs","old_string":"SECRET"}}),
        ),
        103,
    );
    let v = w.view(104);
    let a = agent(&v, "claude:s1");
    assert_eq!(a["state"], "working");
    assert_eq!(a["tool"], "Edit");
    assert_eq!(a["detail"], "main.rs");
    assert_eq!(a["tools"], 2);
    let stored = serde_json::to_string(&w).unwrap();
    assert!(!stored.contains("SECRET"), "{stored}");
    assert!(!stored.contains("deploy"));

    w.ingest(
        &claude(
            "Notification",
            json!({"notification_type":"permission_prompt","message":"Claude needs your permission to use Bash"}),
        ),
        110,
    );
    let v = w.view(111);
    assert_eq!(v["needs_you"], 1);
    assert_eq!(agent(&v, "claude:s1")["state"], "waiting");
    assert_eq!(
        agent(&v, "claude:s1")["why"],
        "Claude needs your permission to use Bash"
    );
    w.ingest(&claude("Stop", json!({})), 120);
    assert_eq!(agent(&w.view(121), "claude:s1")["state"], "idle");
    w.ingest(&claude("SessionEnd", json!({"reason":"exit"})), 130);
    assert_eq!(agent(&w.view(131), "claude:s1")["state"], "done");
}

#[test]
fn subagents_form_a_chain_under_their_session() {
    let mut w = Watch::default();
    w.ingest(
        &claude(
            "SubagentStart",
            json!({"agent_id":"a1","agent_type":"Explore"}),
        ),
        10,
    );
    w.ingest(
        &claude(
            "PreToolUse",
            json!({"agent_id":"a1","agent_type":"Explore","tool_name":"Read","tool_input":{"file_path":"/x/y.md"}}),
        ),
        11,
    );
    let v = w.view(12);
    let child = agent(&v, "claude:s1/a1");
    assert_eq!(child["parent"], "claude:s1");
    assert_eq!(child["sub"], "Explore");
    assert_eq!(child["state"], "working");
    let parent_name = agent(&v, "claude:s1")["name"].as_str().unwrap().to_owned();
    assert_eq!(child["name"], format!("{parent_name} · Explore"));
    assert_eq!(child["sprite"], agent(&v, "claude:s1")["sprite"]);
    w.ingest(&claude("SubagentStop", json!({"agent_id":"a1"})), 13);
    assert_eq!(agent(&w.view(14), "claude:s1/a1")["state"], "done");
    w.ingest(&claude("SessionEnd", json!({})), 15);
    assert_eq!(agent(&w.view(16), "claude:s1")["state"], "done");
}

#[test]
fn repeats_and_silence_raise_attention() {
    let mut w = Watch::default();
    for t in 0..LOOP_REPEATS as u64 {
        w.ingest(
            &claude(
                "PreToolUse",
                json!({"tool_name":"Bash","tool_input":{"command":"npm test"}}),
            ),
            t,
        );
    }
    let v = w.view(10);
    assert_eq!(agent(&v, "claude:s1")["looping"], true);
    assert_eq!(v["needs_you"], 1);
    w.ingest(
        &claude(
            "PreToolUse",
            json!({"tool_name":"Bash","tool_input":{"command":"npm run build"}}),
        ),
        20,
    );
    let v = w.view(21);
    assert_eq!(agent(&v, "claude:s1")["looping"], false);
    let v = w.view(20 + QUIET_SECS);
    assert_eq!(agent(&v, "claude:s1")["quiet"], true);
    assert_eq!(agent(&v, "claude:s1")["fresh"], "recent");
}

#[test]
fn labels_rename_and_validate() {
    let mut w = Watch::default();
    w.ingest(&claude("SessionStart", json!({})), 1);
    let default = agent(&w.view(2), "claude:s1")["name"].clone();
    assert_eq!(default, default_name("claude:s1"));
    w.label(
        "agent:claude:s1",
        &json!({"name":"Docs bot\u{202e}","sprite":"owl","color":"teal","task":"Write the guide"}),
    )
    .unwrap();
    let v = w.view(3);
    let a = agent(&v, "claude:s1");
    assert_eq!(a["name"], "Docs bot");
    assert_eq!(a["sprite"], "owl");
    assert_eq!(a["color"], "teal");
    assert_eq!(a["task"], "Write the guide");
    for bad in [
        json!({"sprite":"dragon"}),
        json!({"color":"#fff"}),
        json!({"name":"x".repeat(MAX_NAME + 1)}),
        json!({"name":7}),
    ] {
        assert!(w.label("agent:claude:s1", &bad).is_err());
    }
    assert!(w.label("agent:claude:nope", &json!({"name":"x"})).is_err());
    assert!(w.label("folder:/elsewhere", &json!({"name":"x"})).is_err());
    w.label(
        "agent:claude:s1",
        &json!({"name":"","sprite":"","color":"","task":""}),
    )
    .unwrap();
    assert!(w.labels.is_empty());
    assert_eq!(agent(&w.view(4), "claude:s1")["name"], default);
}

#[test]
fn folder_labels_name_every_agent_there() {
    let mut w = Watch::default();
    w.ingest(&claude("SessionStart", json!({})), 1);
    let mut second = claude("SessionStart", json!({}));
    second.session = "s2".into();
    w.ingest(&second, 2);
    w.label(
        "folder:/work/sva",
        &json!({"name":"Sva crew","sprite":"robot"}),
    )
    .unwrap();
    let v = w.view(3);
    assert_eq!(agent(&v, "claude:s1")["name"], "Sva crew");
    assert_eq!(agent(&v, "claude:s2")["name"], "Sva crew 2");
    assert_eq!(agent(&v, "claude:s2")["sprite"], "robot");
    assert_eq!(v["folders"][0]["place"], "work/sva");
}

#[test]
fn registry_is_bounded_and_forget_works() {
    let mut w = Watch::default();
    for i in 0..(MAX_AGENTS + 5) {
        let mut r = claude("SessionStart", json!({}));
        r.session = format!("s{i}");
        w.ingest(&r, i as u64);
    }
    assert_eq!(w.agents.len(), MAX_AGENTS);
    assert!(w.agents.iter().all(|a| a.key != "claude:s0"));
    for _ in 0..(MAX_STEPS + 10) {
        w.ingest(&claude("UserPromptSubmit", json!({})), 1000);
    }
    assert!(w.agents.iter().all(|a| a.steps.len() <= MAX_STEPS));
    w.ingest(&claude("SessionEnd", json!({})), 1001);
    w.label("agent:claude:s1", &json!({"name":"Kept?"}))
        .unwrap();
    assert_eq!(w.forget("finished").unwrap(), 1);
    assert!(w.labels.is_empty());
    assert!(w.forget("claude:none").is_err());
    assert_eq!(w.forget("claude:s7").unwrap(), 1);
}

#[test]
fn report_requests_round_trip_and_reject_bad_input() {
    let r = claude(
        "PreToolUse",
        json!({"tool_name":"Read","tool_input":{"file_path":"/a/b.txt"}}),
    );
    let back = Report::from_request(&r.to_request()).unwrap();
    assert_eq!(back, r);
    for bad in [
        json!({"op":"watch_event","provider":"claude","session":"../../etc"}),
        json!({"op":"watch_event","provider":"claude","session":"s","event":"rm"}),
        json!({"op":"watch_event","provider":"x y","session":"s"}),
        json!({"op":"watch_event","provider":"claude","session":"s","folder":"/a\nb"}),
        json!({"op":"watch_event","provider":"claude","session":"s","tool":5}),
    ] {
        assert!(Report::from_request(&bad).is_err(), "{bad}");
    }
}

#[test]
fn other_payloads() {
    assert!(hook::claude("claude", &json!({"hook_event_name":"Stop"})).is_none());
    assert!(
        hook::claude(
            "claude",
            &json!({"session_id":"s","hook_event_name":"Notification","notification_type":"auth_success"})
        )
        .is_none()
    );
    let c = hook::codex_notify(&json!({"type":"agent-turn-complete","thread-id":"t-1","cwd":"/w","last-assistant-message":"SECRET"})).unwrap();
    assert_eq!(c.event, Some(Event::Idle));
    assert_eq!(c.session, "t-1");
    assert!(!format!("{c:?}").contains("SECRET"));
    assert!(hook::codex_notify(&json!({"type":"other","thread-id":"t"})).is_none());
    let g = hook::generic(&json!({"session":"job-7","event":"working","title":"Nightly triage","parent":"lead","provider":"opencode"})).unwrap();
    assert_eq!(g.event, Some(Event::Prompt));
    let mut w = Watch::default();
    w.ingest(&g, 5);
    let v = w.view(6);
    assert_eq!(agent(&v, "opencode:job-7")["parent"], "opencode:lead");
    assert_eq!(agent(&v, "opencode:job-7")["task"], "Nightly triage");
    assert!(hook::generic(&json!({"session":"x","event":"explode"})).is_none());
}

#[test]
fn branch_reads_head_without_git() {
    let dir = std::env::temp_dir().join(format!("pigeon-watch-{}", std::process::id()));
    let sub = dir.join("repo/src");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::create_dir_all(dir.join("repo/.git")).unwrap();
    std::fs::write(dir.join("repo/.git/HEAD"), "ref: refs/heads/feat/watch\n").unwrap();
    assert_eq!(
        hook::branch(sub.to_str().unwrap()).as_deref(),
        Some("feat/watch")
    );
    std::fs::create_dir_all(dir.join("wt")).unwrap();
    std::fs::create_dir_all(dir.join("gitdir")).unwrap();
    std::fs::write(dir.join("gitdir/HEAD"), "0123456789abcdef\n").unwrap();
    std::fs::write(
        dir.join("wt/.git"),
        format!("gitdir: {}\n", dir.join("gitdir").display()),
    )
    .unwrap();
    assert_eq!(
        hook::branch(dir.join("wt").to_str().unwrap()).as_deref(),
        Some("detached 0123456")
    );
    assert!(hook::branch("relative/path").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn subagent_stop_only_finishes_an_existing_subagent() {
    let mut w = Watch::default();
    w.ingest(&claude("SubagentStop", json!({"agent_id":"ghost"})), 1);
    assert!(w.agents.is_empty());

    w.ingest(
        &claude(
            "SubagentStart",
            json!({"agent_id":"real","agent_type":"Explore"}),
        ),
        2,
    );
    w.ingest(&claude("SubagentStop", json!({"agent_id":"real"})), 3);
    assert_eq!(agent(&w.view(4), "claude:s1/real")["state"], "done");
    assert_eq!(w.agents.len(), 2);
}

#[test]
fn pins_and_tags_are_bounded_and_inherited() {
    let mut w = Watch::default();
    w.ingest(&claude("SessionStart", json!({})), 1);
    w.ingest(
        &claude(
            "SubagentStart",
            json!({"agent_id":"a1","agent_type":"Explore"}),
        ),
        2,
    );
    let v = w.view(3);
    assert_eq!(agent(&v, "claude:s1")["pinned"], false);
    assert_eq!(agent(&v, "claude:s1")["tags"], json!([]));
    w.label(
        "agent:claude:s1",
        &json!({"pinned":true,"tags":["#release"," docs ","Release",""]}),
    )
    .unwrap();
    w.label("folder:/work/sva", &json!({"tags":["sva"]}))
        .unwrap();
    let v = w.view(4);
    let a = agent(&v, "claude:s1");
    assert_eq!(a["pinned"], true);
    assert_eq!(a["own_pinned"], true);
    // A leading # is dropped and repeats are kept once, ignoring case.
    assert_eq!(a["own_tags"], json!(["release", "docs"]));
    assert_eq!(a["tags"], json!(["sva", "release", "docs"]));
    // The helper follows its parent's pin and tags without its own label.
    let helper = agent(&v, "claude:s1/a1");
    assert_eq!(helper["pinned"], true);
    assert_eq!(helper["own_pinned"], false);
    assert_eq!(helper["tags"], json!(["sva", "release", "docs"]));
    for bad in [
        json!({"pinned":"yes"}),
        json!({"tags":"release"}),
        json!({"tags":[7]}),
        json!({"tags":["x".repeat(MAX_TAG + 1)]}),
        json!({"tags":["a","b","c","d","e","f","g"]}),
    ] {
        assert!(w.label("agent:claude:s1", &bad).is_err(), "{bad}");
    }
    // Unpinning and clearing the tags removes an otherwise empty label.
    w.label("agent:claude:s1", &json!({"pinned":false,"tags":[]}))
        .unwrap();
    assert!(!w.labels.contains_key("agent:claude:s1"));
    // A saved registry from before pins loads without them.
    let old: Watch = serde_json::from_value(json!({"labels":{"agent:x":{"name":"Old"}}})).unwrap();
    assert!(!old.labels["agent:x"].pinned);
}

fn ctl(event: &str, extra: Value) -> Report {
    let mut r = claude(event, extra);
    r.control = true;
    r.hook = Some(event.into());
    r
}

#[test]
fn control_needs_a_control_mode_hook() {
    let mut w = Watch::default();
    w.ingest(&claude("SessionStart", json!({})), 1);
    assert_eq!(
        w.command("claude:s1", &json!({"action":"pause"}), 2),
        Err("no_control".into())
    );
    assert_eq!(agent(&w.view(2), "claude:s1")["control"], false);
    // Plain hooks never get a directive, even with a queue.
    w.ingest(&ctl("SessionStart", json!({})), 3);
    w.command("claude:s1", &json!({"action":"pause"}), 4)
        .unwrap();
    assert_eq!(
        w.directive(&claude("PreToolUse", json!({"tool_name":"Bash"}))),
        Directive::None
    );
    assert!(
        w.command("claude:nope", &json!({"action":"pause"}), 4)
            .is_err()
    );
    assert!(
        w.command("claude:s1", &json!({"action":"explode"}), 4)
            .is_err()
    );
}

#[test]
fn pause_holds_tools_stop_ends_the_turn_and_messages_reach_the_main_thread() {
    let mut w = Watch::default();
    let start = ctl(
        "SessionStart",
        json!({"transcript_path":"/home/a/.claude/projects/x/s1.jsonl"}),
    );
    w.ingest(&start, 1);
    let tool = ctl(
        "PreToolUse",
        json!({"tool_name":"Bash","tool_input":{"command":"ls"}}),
    );
    assert_eq!(w.directive(&tool), Directive::None);

    w.command("claude:s1", &json!({"action":"pause"}), 2)
        .unwrap();
    let v = w.view(2);
    assert_eq!(agent(&v, "claude:s1")["paused"], true);
    assert_eq!(w.directive(&tool), Directive::Hold);
    // A paused session holds its helpers' tools too.
    let helper = ctl("PreToolUse", json!({"tool_name":"Read","agent_id":"a1"}));
    assert_eq!(w.directive(&helper), Directive::Hold);
    assert_eq!(w.poll("claude", "s1"), "hold");
    w.command("claude:s1/a1", &json!({"action":"resume"}), 3)
        .unwrap_or(());
    w.command("claude:s1", &json!({"action":"resume"}), 3)
        .unwrap();
    assert_eq!(w.poll("claude", "s1"), "go");

    // Messages: bounded, cleaned, cancellable, delivered once.
    for bad in [
        json!({"action":"message"}),
        json!({"action":"message","text":"  "}),
        json!({"action":"message","text":"x".repeat(MAX_NOTE + 1)}),
    ] {
        assert!(w.command("claude:s1", &bad, 4).is_err());
    }
    w.command(
        "claude:s1",
        &json!({"action":"message","text":"Use the staging DB\u{202e}\nthanks"}),
        4,
    )
    .unwrap();
    w.command("claude:s1", &json!({"action":"message","text":"Second"}), 5)
        .unwrap();
    w.command("claude:s1", &json!({"action":"cancel","id":2}), 5)
        .unwrap();
    assert_eq!(
        w.command("claude:s1", &json!({"action":"cancel","id":2}), 5),
        Err("already_delivered".into())
    );
    assert_eq!(
        agent(&w.view(5), "claude:s1")["notes"][0]["text"],
        "Use the staging DB\nthanks"
    );
    // A helper's hook never takes the owner's message.
    let helper_done = ctl("PostToolUse", json!({"tool_name":"Read","agent_id":"a1"}));
    assert_eq!(w.directive(&helper_done), Directive::None);
    let done = ctl("PostToolUse", json!({"tool_name":"Bash"}));
    assert_eq!(
        w.directive(&done),
        Directive::Context(
            "Message from the user, sent from Pigeon:\nUse the staging DB\nthanks".into()
        )
    );
    assert_eq!(w.directive(&done), Directive::None);
    for i in 0..MAX_NOTES {
        w.command(
            "claude:s1",
            &json!({"action":"message","text":format!("n{i}")}),
            6,
        )
        .unwrap();
    }
    assert_eq!(
        w.command(
            "claude:s1",
            &json!({"action":"message","text":"one more"}),
            6
        ),
        Err("too_many_messages".into())
    );
    match w.directive(&ctl("Stop", json!({}))) {
        Directive::Continue(t) => assert!(t.ends_with("n0\n\nn1\n\nn2\n\nn3\n\nn4")),
        other => panic!("{other:?}"),
    }

    // Stop wins over a pause and is used once.
    w.command("claude:s1", &json!({"action":"pause"}), 7)
        .unwrap();
    w.command("claude:s1", &json!({"action":"stop"}), 7)
        .unwrap();
    assert_eq!(agent(&w.view(7), "claude:s1")["stopping"], true);
    assert_eq!(w.poll("claude", "s1"), "stop");
    w.command("claude:s1", &json!({"action":"stop"}), 7)
        .unwrap();
    assert_eq!(w.directive(&tool), Directive::Stop);
    assert_eq!(w.directive(&tool), Directive::None);

    // The controls survive a restart of the registry, and end with the session.
    w.command("claude:s1", &json!({"action":"pause"}), 8)
        .unwrap();
    let saved: Watch = serde_json::from_str(&serde_json::to_string(&w).unwrap()).unwrap();
    assert!(saved.controls["claude:s1"].paused);
    w.ingest(&ctl("SessionEnd", json!({})), 9);
    assert!(w.controls.is_empty());
    assert_eq!(
        w.command("claude:s1", &json!({"action":"pause"}), 10),
        Err("agent_finished".into())
    );
}

#[test]
fn control_fields_round_trip_and_reject_bad_input() {
    let r = ctl("Stop", json!({}));
    let mut req = r.to_request();
    req["transcript"] = json!("/x/projects/p/s1.jsonl");
    let back = Report::from_request(&req).unwrap();
    assert!(back.control);
    assert_eq!(back.hook.as_deref(), Some("Stop"));
    assert_eq!(back.transcript.as_deref(), Some("/x/projects/p/s1.jsonl"));
    // Unknown hook names are dropped; wrong types are refused.
    req["hook"] = json!("Mystery");
    assert_eq!(Report::from_request(&req).unwrap().hook, None);
    req["control"] = json!("yes");
    assert!(Report::from_request(&req).is_err());
}
