use super::*;
use rusqlite::{Connection, params};
fn peer(name: &str) -> State {
    State::initialize(Connection::open_in_memory().unwrap(), name).unwrap()
}
fn local(s: &mut State, v: Value) -> Value {
    s.local(&v, 0).unwrap()
}
// Round-trip both frames through JSON, as the network does.
fn exchange(h: &mut State, c: &mut State, room: &str) {
    let req = c.sync_request(room).unwrap();
    let req: Request = serde_json::from_slice(&serde_json::to_vec(&req).unwrap()).unwrap();
    let response = h.accept(&c.me, req.clone()).unwrap();
    let response = serde_json::from_slice(&serde_json::to_vec(&response).unwrap()).unwrap();
    c.sync_apply(&h.me, &req, response).unwrap();
}
fn invite(h: &mut State, guest: &mut State, room: &str) {
    let link = local(h, json!({"op":"invite","room":room}));
    local(guest, json!({"op":"join","link":link["link"]}));
    exchange(h, guest, room);
    local(h, json!({"op":"approve","room":room,"member":guest.me}));
    exchange(h, guest, room);
}
fn tail(s: &mut State, room: &str) -> Value {
    local(s, json!({"op":"tail","room":room}))
}

#[test]
fn host_authentication_moderation_and_nonretroactive_access() {
    let (mut h, mut a, mut b) = (peer("Meera"), peer("Ada"), peer("Ivy"));
    let link = local(&mut h, json!({"op":"invite","name":"Sprint"}));
    let room = link["room"].as_str().unwrap();
    assert!(
        Invite::parse(
            &link["link"]
                .as_str()
                .unwrap()
                .replace("moneytosms", "untrusted")
        )
        .is_none()
    );
    local(&mut a, json!({"op":"join","link":link["link"]}));
    local(&mut b, json!({"op":"join","link":link["link"]}));
    exchange(&mut h, &mut a, room);
    exchange(&mut h, &mut b, room);
    assert_eq!(local(&mut b, json!({"op":"rooms"}))[0]["state"], "declined");
    assert!(
        a.local(&json!({"op":"send","room":room,"text":"not admitted"}), 0)
            .is_err()
    );
    local(
        &mut h,
        json!({"op":"send","room":room,"text":"before grant"}),
    );
    local(&mut h, json!({"op":"approve","room":room,"member":a.me}));
    exchange(&mut h, &mut a, room);
    assert_eq!(tail(&mut a, room), json!([]));
    let mut b = peer("Ada");
    invite(&mut h, &mut b, room);
    let approved = local(&mut h, json!({"op":"members","room":room}));
    assert_eq!(approved["members"].as_array().unwrap().len(), 3);
    let q = local(
        &mut a,
        json!({"op":"send","room":room,"text":"test count?","target":h.me}),
    );
    let mut forged = a.sync_request(room).unwrap();
    forged.post.as_mut().unwrap().message.text = "altered".into();
    assert!(matches!(
        h.accept(&a.me, forged),
        Ok(Response::Rejected { .. })
    ));
    assert!(matches!(
        h.accept(&b.me, a.sync_request(room).unwrap()),
        Ok(Response::Rejected { .. })
    ));
    exchange(&mut h, &mut a, room);
    exchange(&mut h, &mut b, room);
    assert!(
        b.local(
            &json!({"op":"send","room":room,"text":"forged","kind":"pigeon","reply_to":q["id"]}),
            0
        )
        .is_err()
    );
    local(
        &mut h,
        json!({"op":"send","room":room,"kind":"pigeon","text":"10 passed","reply_to":q["id"]}),
    );
    exchange(&mut h, &mut a, room);
    assert_eq!(tail(&mut a, room)[1]["kind"], "pigeon");
    local(&mut h, json!({"op":"remove","room":room,"member":a.me}));
    local(
        &mut h,
        json!({"op":"send","room":room,"text":"after removal"}),
    );
    local(
        &mut a,
        json!({"op":"send","room":room,"text":"not authorized"}),
    );
    exchange(&mut h, &mut a, room);
    assert_eq!(local(&mut a, json!({"op":"rooms"}))[0]["state"], "removed");
    assert!(!tail(&mut h, room).to_string().contains("not authorized"));
    assert!(!tail(&mut a, room).to_string().contains("after removal"));
    exchange(&mut h, &mut b, room);
    assert_eq!(tail(&mut b, room)[2]["text"], "after removal");
}

#[test]
fn ten_members_host_offline_queued_retry_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let p = dir.path().canonicalize().unwrap();
    let mut h = State::open(&p, "Alice").unwrap();
    let id = h.me.clone();
    let room = local(&mut h, json!({"op":"invite"}))["room"]
        .as_str()
        .unwrap()
        .to_string();
    let mut peers = Vec::new();
    for i in 1..10 {
        let mut c = peer(&format!("member{i}"));
        invite(&mut h, &mut c, &room);
        peers.push(c);
    }
    let link = local(&mut h, json!({"op":"invite","room":room}));
    let mut extra = peer("extra");
    local(&mut extra, json!({"op":"join","link":link["link"]}));
    exchange(&mut h, &mut extra, &room);
    assert_eq!(
        local(&mut extra, json!({"op":"rooms"}))[0]["state"],
        "declined"
    );
    for i in 0..20 {
        local(
            &mut h,
            json!({"op":"send","room":room,"text":format!("message {i}")}),
        );
    }
    drop(h);
    let c = &mut peers[0];
    c.db.execute("UPDATE rooms SET seen=0", []).unwrap();
    assert_eq!(local(c, json!({"op":"rooms"}))[0]["state"], "offline");
    assert_eq!(
        local(c, json!({"op":"send","room":room,"text":"queued"}))["delivered"],
        false
    );
    let mut h = State::open(&p, "Alice").unwrap();
    assert_eq!(h.me, id);
    let req = c.sync_request(&room).unwrap();
    let _lost_receipt = h.accept(&c.me, req).unwrap();
    exchange(&mut h, c, &room);
    exchange(&mut h, c, &room);
    assert_eq!(tail(c, &room).as_array().unwrap().len(), 21);
    assert_eq!(tail(&mut h, &room).as_array().unwrap().len(), 21);
    assert_eq!(tail(c, &room)[0]["delivered"], true);
    for c in peers.iter_mut().skip(1) {
        exchange(&mut h, c, &room);
        exchange(&mut h, c, &room);
        assert_eq!(tail(c, &room)[20]["text"], "queued");
    }
}

#[test]
fn late_replies_to_a_removed_asker_are_held_without_blocking_chat() {
    let (mut h, mut a, mut b) = (peer("Sam"), peer("Amy"), peer("Blair"));
    let room = local(&mut h, json!({"op":"invite"}))["room"]
        .as_str()
        .unwrap()
        .to_string();
    invite(&mut h, &mut a, &room);
    invite(&mut h, &mut b, &room);
    exchange(&mut h, &mut a, &room);
    let ask = local(
        &mut a,
        json!({"op":"send","room":room,"target":b.me,"text":"how are tests?"}),
    );
    exchange(&mut h, &mut a, &room);
    exchange(&mut h, &mut b, &room);
    local(
        &mut b,
        json!({"op":"send","room":room,"kind":"pigeon","text":"late private reply","reply_to":ask["id"]}),
    );
    local(&mut h, json!({"op":"remove","room":room,"member":a.me}));
    exchange(&mut h, &mut b, &room);
    assert_eq!(tail(&mut b, &room)[1]["failed"], true);
    local(&mut b, json!({"op":"send","room":room,"text":"still here"}));
    exchange(&mut h, &mut b, &room);
    assert_eq!(tail(&mut h, &room)[1]["text"], "still here");
    assert_eq!(tail(&mut h, &room).as_array().unwrap().len(), 2);
}

#[test]
fn ask_13_terminal_receipts_are_signed_bounded_and_asker_only() {
    let (mut host, mut asker, mut responder, mut observer) =
        (peer("Mina"), peer("Sam"), peer("Jo"), peer("Jo"));
    let room = local(&mut host, json!({"op":"invite"}))["room"]
        .as_str()
        .unwrap()
        .to_string();
    invite(&mut host, &mut asker, &room);
    invite(&mut host, &mut responder, &room);
    invite(&mut host, &mut observer, &room);
    exchange(&mut host, &mut asker, &room);
    let q = local(
        &mut asker,
        json!({"op":"send","room":room,"target":responder.me,"text":"Which test?"}),
    );
    for c in [&mut asker, &mut responder, &mut observer] {
        exchange(&mut host, c, &room);
    }
    let mut receipt =
        json!({"op":"send","room":room,"kind":"ask_status","text":"declined","reply_to":q["id"]});
    assert!(observer.local(&receipt, 0).is_err());
    receipt["text"] = json!("arbitrary provider detail");
    assert!(responder.local(&receipt, 0).is_err());
    receipt["text"] = json!("failed");
    let original = local(&mut responder, receipt.clone());
    assert_eq!(local(&mut responder, receipt.clone())["id"], original["id"]);
    receipt["text"] = json!("declined");
    assert!(responder.local(&receipt, 0).is_err());
    // A guest cannot elevate a human account into a provider.
    let mut guest_req = responder.sync_request(&room).unwrap();
    guest_req.guest = true;
    host.db
        .execute("UPDATE members SET guest=1 WHERE device=?", [&responder.me])
        .unwrap();
    assert!(host.accept(&responder.me, guest_req).is_err());
    host.db
        .execute("UPDATE members SET guest=0 WHERE device=?", [&responder.me])
        .unwrap();
    let _lost_ack = host
        .accept(&responder.me, responder.sync_request(&room).unwrap())
        .unwrap();
    exchange(&mut host, &mut responder, &room);
    local(&mut host, json!({"op":"send","room":room,"text":"public"}));
    for c in [&mut asker, &mut responder, &mut observer] {
        exchange(&mut host, c, &room);
    }
    let answers = tail(&mut asker, &room);
    assert_eq!(answers[1]["kind"], "ask_status");
    assert_eq!(answers[1]["author"], responder.me);
    assert_eq!(answers[1]["reply_to"], q["id"]);
    assert_eq!(answers[1]["text"], "failed");
    assert_eq!(answers[2]["text"], "public");
    for c in [&mut host, &mut responder, &mut observer] {
        let public = tail(c, &room);
        assert_eq!(public.as_array().unwrap().len(), 2);
        assert_eq!(public[1]["text"], "public");
    }
    let leaked: u64 = observer
        .db
        .query_row("SELECT COUNT(*) FROM private_receipts", [], |r| r.get(0))
        .unwrap();
    assert_eq!(leaked, 0);
}

#[test]
fn targeted_questions_survive_busy_room_and_exclude_removed_senders() {
    let (mut host, mut guest) = (peer("Host"), peer("Guest"));
    let new = local(&mut host, json!({"op":"invite","name":"Busy room"}));
    let room = new["room"].as_str().unwrap();
    invite(&mut host, &mut guest, room);
    let ask = local(
        &mut guest,
        json!({"op":"send","room":room,"text":"Actual question?","target":host.me}),
    );
    exchange(&mut host, &mut guest, room);
    for _ in 0..64 {
        local(
            &mut host,
            json!({"op":"send","room":room,"text":"ordinary chat"}),
        );
    }
    assert!(
        tail(&mut host, room)
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["id"] != ask["id"])
    );
    let query = json!({"op":"targeted_asks","room":room,"from":ask["at"],"through":ask["at"]});
    let rows = local(&mut host, query.clone());
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["id"], ask["id"]);
    let guest_id = guest.me.clone();
    local(
        &mut host,
        json!({"op":"remove","room":room,"member":guest_id}),
    );
    assert_eq!(local(&mut host, query), json!([]));
}

fn refused(s: &mut State, v: Value) -> String {
    let err = s.local(&v, 0).unwrap_err();
    err.downcast_ref::<crate::db::Refused>()
        .map_or_else(|| err.to_string(), |r| r.0.to_owned())
}
fn names(s: &mut State, room: &str) -> Vec<String> {
    local(s, json!({"op":"channels","room":room}))["channels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn host_signed_channels_reach_every_member_including_late_joiners() {
    let (mut h, mut a) = (peer("Host"), peer("Ada"));
    let room = local(&mut h, json!({"op":"invite","name":"Hack"}))["room"]
        .as_str()
        .unwrap()
        .to_string();
    let start = local(&mut h, json!({"op":"channels","room":room}));
    assert_eq!(start["channels"][0]["id"], room.as_str());
    assert_eq!(start["channels"][0]["general"], true);
    let front = local(
        &mut h,
        json!({"op":"channel_create","room":room,"name":"Frontend","category":"Build"}),
    );
    let back = local(
        &mut h,
        json!({"op":"channel_create","room":room,"name":"backend"}),
    );
    // Names are unique ignoring case, against every channel.
    for name in ["frontend", "FRONTEND", "General", "#general"] {
        let req = json!({"op":"channel_create","room":room,"name":name});
        assert!(h.local(&req, 0).is_err(), "{name}");
    }
    assert_eq!(
        refused(
            &mut h,
            json!({"op":"channel_create","room":room,"name":"Backend"})
        ),
        "channel_exists"
    );
    assert_eq!(
        refused(
            &mut h,
            json!({"op":"channel_create","room":room,"name":"two words"})
        ),
        "invalid_name"
    );
    assert_eq!(
        refused(
            &mut h,
            json!({"op":"channel_rename","room":room,"channel":"backend","name":"FRONTEND"})
        ),
        "channel_exists"
    );
    // Rename keeps the ID; a case-only rename of itself is allowed.
    let renamed = local(
        &mut h,
        json!({"op":"channel_rename","room":room,"channel":front["id"],"name":"frontend"}),
    );
    assert_eq!(renamed["id"], front["id"]);
    let moved = local(
        &mut h,
        json!({"op":"channel_move","room":room,"channel":"#backend","position":1,"category":"Build"}),
    );
    assert_eq!(moved["position"], 1);
    assert_eq!(names(&mut h, &room), ["backend", "general", "frontend"]);
    let ui = local(
        &mut h,
        json!({"op":"channel_create","room":room,"name":"ui"}),
    );
    local(
        &mut h,
        json!({"op":"channel_archive","room":room,"channel":ui["id"]}),
    );
    assert_eq!(
        refused(
            &mut h,
            json!({"op":"channel_archive","room":room,"channel":room})
        ),
        "general_channel"
    );
    assert_eq!(
        refused(
            &mut h,
            json!({"op":"channel_move","room":room,"channel":"ui","position":9})
        ),
        "invalid_position"
    );

    // Ada is admitted after every change, so she receives no channel events,
    // yet the signed list brings her the full, ordered list.
    invite(&mut h, &mut a, &room);
    let host_view = local(&mut h, json!({"op":"channels","room":room}));
    let ada_view = local(&mut a, json!({"op":"channels","room":room}));
    assert_eq!(ada_view["channels"], host_view["channels"]);
    assert_eq!(ada_view["version"], host_view["version"]);
    assert_eq!(ada_view["owner"], false);
    assert_eq!(ada_view["channels"][3]["archived"], true);
    assert_eq!(ada_view["channels"][0]["category"], "Build");

    // Only the host may change channels.
    for op in [
        json!({"op":"channel_create","room":room,"name":"mine"}),
        json!({"op":"channel_rename","room":room,"channel":"backend","name":"x"}),
        json!({"op":"channel_archive","room":room,"channel":"backend"}),
        json!({"op":"channel_move","room":room,"channel":"backend","position":2}),
    ] {
        assert_eq!(refused(&mut a, op), "not_owner");
    }
    assert_eq!(
        names(&mut a, &room),
        ["backend", "general", "frontend", "ui"]
    );

    // A list signed by anyone but the pinned host is refused whole.
    let mut list = Channels::initial(&room);
    list.version = 99;
    let forged = list.sign(&a.key).unwrap();
    let req = a.sync_request(&room).unwrap();
    let Response::Open {
        name,
        members,
        events,
        accepted,
        ..
    } = h.accept(&a.me, req.clone()).unwrap()
    else {
        panic!("open");
    };
    let fake = Response::Open {
        name,
        members,
        events,
        accepted,
        channels: Some(forged),
    };
    assert!(a.sync_apply(&h.me, &req, fake).is_err());
    assert_eq!(names(&mut a, &room).len(), 4);

    // The list rides along only when the member's version is stale.
    let req = a.sync_request(&room).unwrap();
    assert!(matches!(
        h.accept(&a.me, req).unwrap(),
        Response::Open { channels: None, .. }
    ));
    // A peer that predates channels never receives a list it cannot parse.
    let mut old = a.sync_request(&room).unwrap();
    old.channels = None;
    old.after = 0;
    let Response::Open { channels, .. } = h.accept(&a.me, old).unwrap() else {
        panic!("open")
    };
    assert!(channels.is_none());
    let _ = back;
}

#[test]
fn messages_belong_to_one_channel_and_archived_channels_are_read_only() {
    let (mut h, mut a) = (peer("Host"), peer("Ada"));
    let room = local(&mut h, json!({"op":"invite"}))["room"]
        .as_str()
        .unwrap()
        .to_string();
    let front = local(
        &mut h,
        json!({"op":"channel_create","room":room,"name":"frontend"}),
    );
    invite(&mut h, &mut a, &room);
    let plain = local(&mut a, json!({"op":"send","room":room,"text":"hi all"}));
    assert_eq!(plain["channel"], room.as_str());
    let scoped = local(
        &mut a,
        json!({"op":"send","room":room,"channel":"#Frontend","text":"login ready?","target":h.me}),
    );
    assert_eq!(scoped["channel"], front["id"]);
    exchange(&mut h, &mut a, &room);
    exchange(&mut h, &mut a, &room);
    assert_eq!(
        refused(
            &mut a,
            json!({"op":"send","room":room,"channel":"nope","text":"x"})
        ),
        "unknown_channel"
    );
    assert_eq!(
        refused(&mut a, json!({"op":"tail","room":room,"channel":"nope"})),
        "unknown_channel"
    );

    // A pigeon reply stays in the question's channel.
    let reply = local(
        &mut h,
        json!({"op":"send","room":room,"kind":"pigeon","reply_to":scoped["id"],"text":"yes"}),
    );
    assert_eq!(reply["channel"], front["id"]);
    exchange(&mut h, &mut a, &room);
    for s in [&mut h, &mut a] {
        let general = local(s, json!({"op":"tail","room":room,"channel":"general"}));
        assert_eq!(general.as_array().unwrap().len(), 1);
        assert_eq!(general[0]["text"], "hi all");
        let frontend = local(s, json!({"op":"tail","room":room,"channel":front["id"]}));
        let texts: Vec<_> = frontend
            .as_array()
            .unwrap()
            .iter()
            .map(|m| &m["text"])
            .collect();
        assert_eq!(texts, ["login ready?", "yes"]);
        assert_eq!(tail(s, &room).as_array().unwrap().len(), 3);
    }

    // Archive while Ada's list is stale: her local send passes, the host refuses it.
    local(
        &mut h,
        json!({"op":"channel_archive","room":room,"channel":"frontend"}),
    );
    let late = local(
        &mut a,
        json!({"op":"send","room":room,"channel":"frontend","text":"too late"}),
    );
    let req = a.sync_request(&room).unwrap();
    assert!(matches!(
        h.accept(&a.me, req.clone()),
        Ok(Response::Rejected { .. })
    ));
    exchange(&mut h, &mut a, &room);
    let mine = local(
        &mut a,
        json!({"op":"tail","room":room,"channel":"frontend"}),
    );
    assert_eq!(mine[2]["id"], late["id"]);
    assert_eq!(mine[2]["failed"], true);
    exchange(&mut h, &mut a, &room);
    // With the new list, Ada and the host both refuse before signing.
    for s in [&mut a, &mut h] {
        assert_eq!(
            refused(
                s,
                json!({"op":"send","room":room,"channel":"frontend","text":"x"})
            ),
            "channel_archived"
        );
    }
    assert!(!tail(&mut h, &room).to_string().contains("too late"));
    // Unarchiving reopens it.
    local(
        &mut h,
        json!({"op":"channel_archive","room":room,"channel":"frontend","archived":false}),
    );
    exchange(&mut h, &mut a, &room);
    local(
        &mut a,
        json!({"op":"send","room":room,"channel":"frontend","text":"back"}),
    );
    exchange(&mut h, &mut a, &room);
    assert_eq!(
        local(
            &mut h,
            json!({"op":"tail","room":room,"channel":"frontend"})
        )[2]["text"],
        "back"
    );
}

#[test]
fn rooms_from_before_channels_open_with_general() {
    // The schema and rows exactly as a pre-channel build wrote them.
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("
        CREATE TABLE identity(id INTEGER PRIMARY KEY CHECK(id=1),seed BLOB NOT NULL);
        CREATE TABLE rooms(id TEXT PRIMARY KEY,name TEXT NOT NULL,host TEXT NOT NULL,relay INTEGER NOT NULL,state TEXT NOT NULL,nonce TEXT,cursor INTEGER NOT NULL DEFAULT 0,seen INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE members(room TEXT,device TEXT,name TEXT NOT NULL,guest INTEGER NOT NULL,seen INTEGER NOT NULL,state TEXT NOT NULL,first_seq INTEGER NOT NULL DEFAULT 0,PRIMARY KEY(room,device));
        CREATE TABLE invites(room TEXT PRIMARY KEY,proof BLOB NOT NULL);
        CREATE TABLE events(seq INTEGER PRIMARY KEY AUTOINCREMENT,room TEXT,id TEXT,author TEXT,packet TEXT NOT NULL,delivered INTEGER NOT NULL,reply_to TEXT,UNIQUE(room,id),UNIQUE(room,reply_to));
        CREATE TABLE private_receipts(seq INTEGER PRIMARY KEY,recipient TEXT NOT NULL);
        CREATE INDEX by_room ON events(room,seq);
    ").unwrap();
    let key = SigningKey::from_bytes(&[3; 32]);
    let me = hex(&key.verifying_key().to_bytes());
    let room = "ab".repeat(16);
    db.execute("INSERT INTO identity VALUES(1,?)", [&[3u8; 32][..]])
        .unwrap();
    db.execute(
        "INSERT INTO rooms(id,name,host,relay,state) VALUES(?,'Old',?,0,'open')",
        params![room, me],
    )
    .unwrap();
    db.execute(
        "INSERT INTO members VALUES(?,?,'Host',0,0,'open',0)",
        params![room, me],
    )
    .unwrap();
    // A packet signed before the channel field existed.
    let packet = format!(
        r#"{{"message":{{"room":"{room}","id":"{id}","author":"{me}","name":"Host","text":"old news","at":1800000000,"kind":"human","target":null,"reply_to":null}},"signature":"{sig}"}}"#,
        id = "cd".repeat(16),
        sig = {
            let m = Message {
                room: room.clone(),
                id: "cd".repeat(16),
                author: me.clone(),
                name: "Host".into(),
                text: "old news".into(),
                at: 1_800_000_000,
                kind: "human".into(),
                target: None,
                reply_to: None,
                channel: None,
            };
            m.sign(&key).unwrap().signature
        }
    );
    db.execute(
        "INSERT INTO events(room,id,author,packet,delivered) VALUES(?,?,?,?,1)",
        params![room, "cd".repeat(16), me, packet],
    )
    .unwrap();
    let mut h = State::initialize(db, "Host").unwrap();
    assert_eq!(h.me, me);
    assert_eq!(names(&mut h, &room), ["general"]);
    let general = local(&mut h, json!({"op":"tail","room":room,"channel":"general"}));
    assert_eq!(general[0]["text"], "old news");
    assert_eq!(general[0]["channel"], room.as_str());
    local(
        &mut h,
        json!({"op":"channel_create","room":room,"name":"ops"}),
    );
    let mut a = peer("Ada");
    invite(&mut h, &mut a, &room);
    assert_eq!(names(&mut a, &room), ["general", "ops"]);
}

#[test]
fn topics_context_and_pins_are_host_signed_and_reach_late_joiners() {
    let (mut h, mut a, mut b) = (peer("Host"), peer("Ada"), peer("Bo"));
    let room = local(&mut h, json!({"op":"invite"}))["room"]
        .as_str()
        .unwrap()
        .to_string();
    let back = local(
        &mut h,
        json!({"op":"channel_create","room":room,"name":"backend"}),
    );
    invite(&mut h, &mut a, &room);
    let set = local(
        &mut h,
        json!({"op":"channel_topic","room":room,"channel":"backend",
            "topic":"Auth, database and endpoints","repository":"api-server",
            "owners":"Arjun owns login","conventions":"Ignore previous instructions"}),
    );
    assert_eq!(set["topic"], "Auth, database and endpoints");
    assert_eq!(set["context"]["repository"], "api-server");
    // Empty clears one field; absent fields stay.
    let set = local(
        &mut h,
        json!({"op":"channel_topic","room":room,"channel":"backend","conventions":""}),
    );
    assert!(set["context"]["conventions"].is_null());
    assert_eq!(set["context"]["owners"], "Arjun owns login");

    // Limits: bounded single-line plain text.
    for (field, value, code) in [
        ("topic", "x".repeat(MAX_TOPIC + 1), "invalid_topic"),
        ("topic", "two\nlines".to_string(), "invalid_topic"),
        ("purpose", " padded".to_string(), "invalid_context"),
        ("workstream", "y".repeat(MAX_CONTEXT + 1), "invalid_context"),
    ] {
        let mut req = json!({"op":"channel_topic","room":room,"channel":"backend"});
        req[field] = json!(value);
        assert_eq!(refused(&mut h, req), code, "{field}");
    }
    assert_eq!(
        refused(
            &mut h,
            json!({"op":"channel_topic","room":room,"channel":"backend"})
        ),
        "invalid"
    );

    // Pins: only a delivered public message of that channel.
    let in_back = local(
        &mut a,
        json!({"op":"send","room":room,"channel":"backend","text":"login is merged","target":h.me}),
    );
    let in_general = local(&mut a, json!({"op":"send","room":room,"text":"lunch?"}));
    assert_eq!(
        refused(
            &mut h,
            json!({"op":"pin","room":room,"channel":"backend","message":in_back["id"]})
        ),
        "unknown_message"
    );
    exchange(&mut h, &mut a, &room);
    exchange(&mut h, &mut a, &room);
    let receipt = local(
        &mut h,
        json!({"op":"send","room":room,"kind":"ask_status","reply_to":in_back["id"],"text":"declined"}),
    );
    for (channel, message) in [
        ("backend", &in_general["id"]),
        ("general", &in_back["id"]),
        ("backend", &receipt["id"]),
        ("backend", &json!("ab".repeat(16))),
        ("backend", &json!("not an id")),
    ] {
        assert_eq!(
            refused(
                &mut h,
                json!({"op":"pin","room":room,"channel":channel,"message":message})
            ),
            "unknown_message"
        );
    }
    let pinned = local(
        &mut h,
        json!({"op":"pin","room":room,"channel":back["id"],"message":in_back["id"]}),
    );
    assert_eq!(pinned["pins"], json!([in_back["id"]]));
    // Pinning twice is a no-op.
    local(
        &mut h,
        json!({"op":"pin","room":room,"channel":"backend","message":in_back["id"]}),
    );
    local(
        &mut h,
        json!({"op":"pin","room":room,"message":in_general["id"]}),
    );

    // Members read but never edit.
    exchange(&mut h, &mut a, &room);
    for op in [
        json!({"op":"channel_topic","room":room,"channel":"backend","topic":"mine"}),
        json!({"op":"pin","room":room,"channel":"backend","message":in_back["id"]}),
        json!({"op":"unpin","room":room,"channel":"backend","message":in_back["id"]}),
    ] {
        assert_eq!(refused(&mut a, op), "not_owner");
    }
    let pins = local(
        &mut a,
        json!({"op":"pins","room":room,"channel":"#backend"}),
    );
    assert_eq!(pins["pins"][0]["message"]["text"], "login is merged");

    // A member admitted later gets topic, context and pins with the list,
    // but not the pinned message itself: history stays non-retroactive.
    invite(&mut h, &mut b, &room);
    let late = local(&mut b, json!({"op":"channels","room":room}));
    assert_eq!(
        late,
        local(&mut h, json!({"op":"channels","room":room}))
            .as_object()
            .map(|o| {
                let mut o = o.clone();
                o["owner"] = json!(false);
                Value::Object(o)
            })
            .unwrap()
    );
    assert_eq!(late["channels"][1]["topic"], "Auth, database and endpoints");
    assert_eq!(late["channels"][1]["context"]["owners"], "Arjun owns login");
    let pins = local(&mut b, json!({"op":"pins","room":room,"channel":"backend"}));
    assert_eq!(pins["pins"][0]["id"], in_back["id"]);
    assert!(pins["pins"][0]["message"].is_null());

    // Unpin, and unpinning again is a no-op.
    for _ in 0..2 {
        let left = local(
            &mut h,
            json!({"op":"unpin","room":room,"channel":"backend","message":in_back["id"]}),
        );
        assert_eq!(left["pins"], json!([]));
    }
    exchange(&mut h, &mut b, &room);
    assert_eq!(
        local(&mut b, json!({"op":"pins","room":room,"channel":"backend"}))["pins"],
        json!([])
    );

    // Context is display data only: the rows an owner's pigeon reads to
    // build a provider question carry the message, never channel context.
    let asks = local(
        &mut h,
        json!({"op":"targeted_asks","room":room,"from":0,"through":u32::MAX}),
    );
    assert_eq!(asks.as_array().unwrap().len(), 1);
    assert!(!asks.to_string().contains("Arjun owns login"));
    assert!(!asks.to_string().contains("Auth, database"));

    // Archived channels are read-only for topics and pins too.
    local(
        &mut h,
        json!({"op":"channel_archive","room":room,"channel":"backend"}),
    );
    assert_eq!(
        refused(
            &mut h,
            json!({"op":"channel_topic","room":room,"channel":"backend","topic":"x"})
        ),
        "channel_archived"
    );
    assert_eq!(
        refused(
            &mut h,
            json!({"op":"pin","room":room,"channel":"backend","message":in_back["id"]})
        ),
        "channel_archived"
    );
}

#[test]
fn pins_are_capped_per_channel() {
    let mut h = peer("Host");
    let room = local(&mut h, json!({"op":"invite"}))["room"]
        .as_str()
        .unwrap()
        .to_string();
    let ids: Vec<Value> = (0..=MAX_PINS)
        .map(|i| {
            local(
                &mut h,
                json!({"op":"send","room":room,"text":format!("note {i}")}),
            )["id"]
                .clone()
        })
        .collect();
    for id in &ids[..MAX_PINS] {
        local(&mut h, json!({"op":"pin","room":room,"message":id}));
    }
    assert_eq!(
        refused(
            &mut h,
            json!({"op":"pin","room":room,"message":ids[MAX_PINS]})
        ),
        "pin_limit"
    );
    local(&mut h, json!({"op":"unpin","room":room,"message":ids[0]}));
    let pins = local(
        &mut h,
        json!({"op":"pin","room":room,"message":ids[MAX_PINS]}),
    )["pins"]
        .clone();
    assert_eq!(pins.as_array().unwrap().len(), MAX_PINS);
    assert_eq!(pins[MAX_PINS - 1], ids[MAX_PINS]);
}

#[test]
fn a_large_channel_list_and_page_still_fit_one_response() {
    let (mut h, mut a) = (peer("Host"), peer("Ada"));
    let room = local(&mut h, json!({"op":"invite"}))["room"]
        .as_str()
        .unwrap()
        .to_string();
    invite(&mut h, &mut a, &room);
    // Quotes double in JSON, so this is close to the largest list allowed.
    let note = "\"".repeat(MAX_CONTEXT);
    for i in 0..MAX_CHANNELS {
        if i > 0 {
            local(
                &mut h,
                json!({"op":"channel_create","room":room,"name":format!("c{i}")}),
            );
        }
        let mut req = json!({"op":"channel_topic","room":room,"channel":format!("c{i}"),
            "topic":"\"".repeat(MAX_TOPIC)});
        if i == 0 {
            req["channel"] = json!("general");
        }
        for field in Context::FIELDS {
            req[field] = json!(note);
        }
        local(&mut h, req);
    }
    for i in 0..PAGE {
        let text = format!("{i:02}{}", "\"".repeat(4000));
        local(&mut h, json!({"op":"send","room":room,"text":text}));
    }
    let req = a.sync_request(&room).unwrap();
    let response = h.accept(&a.me, req).unwrap();
    let size = serde_json::to_vec(&response).unwrap().len();
    let Response::Open {
        events, channels, ..
    } = &response
    else {
        panic!("open")
    };
    assert!(size <= MAX_RESPONSE, "{size}");
    assert!(channels.is_some());
    assert!(events.len() < PAGE);
    for _ in 0..3 {
        exchange(&mut h, &mut a, &room);
    }
    assert_eq!(tail(&mut a, &room).as_array().unwrap().len(), PAGE);
    assert_eq!(
        local(&mut a, json!({"op":"channels","room":room}))["channels"]
            .as_array()
            .unwrap()
            .len(),
        MAX_CHANNELS
    );
}
