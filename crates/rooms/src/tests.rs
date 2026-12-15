use super::*;
use rusqlite::Connection;
fn peer(name: &str) -> State {
    State::initialize(Connection::open_in_memory().unwrap(), name).unwrap()
}
fn local(s: &mut State, v: Value) -> Value {
    s.local(&v, 0).unwrap()
}
fn exchange(h: &mut State, c: &mut State, room: &str) {
    let req = c.sync_request(room).unwrap();
    let response = h.accept(&c.me, req.clone()).unwrap();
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

fn reply(s: &mut State, room: &str, parent: &Value, text: &str) -> Fallible<Value> {
    s.local(
        &json!({"op":"send","room":room,"text":text,"reply_to":parent["id"]}),
        0,
    )
}

#[test]
fn people_reply_to_messages_in_the_same_room_only() {
    let (mut h, mut a, mut b) = (peer("Mina"), peer("Ada"), peer("Ivy"));
    let room = local(&mut h, json!({"op":"invite","name":"Sprint"}))["room"]
        .as_str()
        .unwrap()
        .to_string();
    let other = local(&mut h, json!({"op":"invite","name":"Other"}))["room"]
        .as_str()
        .unwrap()
        .to_string();
    invite(&mut h, &mut a, &room);
    invite(&mut h, &mut b, &room);
    let q = local(
        &mut a,
        json!({"op":"send","room":room,"target":h.me,"text":"Which branch?"}),
    );
    exchange(&mut h, &mut a, &room);
    exchange(&mut h, &mut b, &room);
    // Many people may answer one message, and may answer each other.
    let first = reply(&mut b, &room, &q, "main, I think").unwrap();
    exchange(&mut h, &mut b, &room);
    // Nobody can reply to a message they have not received yet.
    assert!(reply(&mut a, &room, &first, "too early").is_err());
    exchange(&mut h, &mut a, &room);
    reply(&mut a, &room, &first, "thanks").unwrap();
    exchange(&mut h, &mut a, &room);
    let mine = reply(&mut h, &room, &q, "release branch").unwrap();
    assert_eq!(mine["kind"], "human");
    assert_eq!(mine["reply_to"], q["id"]);
    for c in [&mut a, &mut b] {
        exchange(&mut h, c, &room);
    }
    let rows = tail(&mut b, &room);
    assert_eq!(rows.as_array().unwrap().len(), 4);
    assert_eq!(rows[1]["reply_to"], q["id"]);
    assert_eq!(rows[2]["reply_to"], first["id"]);
    assert_eq!(rows[3]["reply_to"], q["id"]);
    // The owner's pigeon still has exactly one answer slot per question,
    // but once the owner answered in person, no draft can be published.
    assert!(
        h.local(
            &json!({"op":"send","room":room,"kind":"pigeon","text":"draft","reply_to":q["id"]}),
            0
        )
        .is_err()
    );
    let asks = local(
        &mut h,
        json!({"op":"targeted_asks","room":room,"from":q["at"],"through":q["at"]}),
    );
    assert_eq!(asks[0]["id"], q["id"]);
    assert_eq!(asks[0]["replied"], true);

    // Missing parents, parents in another room and self-replies are refused
    // locally and, for a forged post, by the host.
    let elsewhere = local(
        &mut h,
        json!({"op":"send","room":other,"text":"other room"}),
    );
    assert!(reply(&mut h, &room, &elsewhere, "cross").is_err());
    assert!(reply(&mut a, &room, &json!({"id":"0".repeat(32)}), "ghost").is_err());
    for parent in [elsewhere["id"].clone(), json!("0".repeat(32))] {
        let mut req = a.sync_request(&room).unwrap();
        let msg = Message {
            room: room.clone(),
            id: hex(&[9; 16]),
            author: a.me.clone(),
            name: a.name.clone(),
            text: "forged parent".into(),
            at: 1,
            kind: "human".into(),
            target: None,
            reply_to: parent.as_str().map(str::to_owned),
        };
        req.post = Some(msg.sign(&a.key).unwrap());
        assert!(matches!(
            h.accept(&a.me, req),
            Ok(Response::Rejected { .. })
        ));
    }
    assert!(!tail(&mut h, &room).to_string().contains("forged parent"));
}

#[test]
fn answers_and_receipts_stay_one_per_question() {
    let (mut h, mut a, mut b) = (peer("Mina"), peer("Ada"), peer("Ivy"));
    let room = local(&mut h, json!({"op":"invite"}))["room"]
        .as_str()
        .unwrap()
        .to_string();
    invite(&mut h, &mut a, &room);
    invite(&mut h, &mut b, &room);
    exchange(&mut h, &mut a, &room);
    let q = local(
        &mut a,
        json!({"op":"send","room":room,"target":b.me,"text":"Tests green?"}),
    );
    exchange(&mut h, &mut a, &room);
    exchange(&mut h, &mut b, &room);
    // A teammate's human reply does not take the pigeon's answer slot.
    reply(&mut h, &room, &q, "I saw one flaky test").unwrap();
    exchange(&mut h, &mut b, &room);
    local(
        &mut b,
        json!({"op":"send","room":room,"kind":"pigeon","text":"Yes, 40 pass","reply_to":q["id"]}),
    );
    exchange(&mut h, &mut b, &room);
    assert_eq!(tail(&mut h, &room)[2]["kind"], "pigeon");
    // A second terminal response is refused locally and by the host.
    let second = json!({"op":"send","room":room,"kind":"pigeon","text":"again","reply_to":q["id"]});
    assert!(b.local(&second, 0).is_err());
    let receipt =
        json!({"op":"send","room":room,"kind":"ask_status","text":"failed","reply_to":q["id"]});
    assert!(b.local(&receipt, 0).is_err());
    let mut req = b.sync_request(&room).unwrap();
    let msg = Message {
        room: room.clone(),
        id: hex(&[7; 16]),
        author: b.me.clone(),
        name: b.name.clone(),
        text: "second answer".into(),
        at: 1,
        kind: "pigeon".into(),
        target: None,
        reply_to: q["id"].as_str().map(str::to_owned),
    };
    req.post = Some(msg.sign(&b.key).unwrap());
    assert!(matches!(
        h.accept(&b.me, req),
        Ok(Response::Rejected { .. })
    ));
    // A pigeon answers only a root question, never a reply that mentions it.
    let follow = local(
        &mut a,
        json!({"op":"send","room":room,"target":b.me,"text":"And lint?","reply_to":q["id"]}),
    );
    exchange(&mut h, &mut a, &room);
    exchange(&mut h, &mut b, &room);
    assert!(
        b.local(
            &json!({"op":"send","room":room,"kind":"pigeon","text":"lint ok","reply_to":follow["id"]}),
            0
        )
        .is_err()
    );
    let asks = local(
        &mut b,
        json!({"op":"targeted_asks","room":room,"from":0,"through":u64::MAX >> 1}),
    );
    assert_eq!(asks.as_array().unwrap().len(), 1);
    assert_eq!(asks[0]["id"], q["id"]);
    assert_eq!(asks[0]["replied"], false);
}

#[test]
fn private_receipts_cannot_be_replied_to() {
    let (mut h, mut a) = (peer("Mina"), peer("Ada"));
    let room = local(&mut h, json!({"op":"invite"}))["room"]
        .as_str()
        .unwrap()
        .to_string();
    invite(&mut h, &mut a, &room);
    let q = local(
        &mut a,
        json!({"op":"send","room":room,"target":h.me,"text":"Release today?"}),
    );
    exchange(&mut h, &mut a, &room);
    let receipt = local(
        &mut h,
        json!({"op":"send","room":room,"kind":"ask_status","text":"declined","reply_to":q["id"]}),
    );
    exchange(&mut h, &mut a, &room);
    assert_eq!(tail(&mut a, &room)[1]["kind"], "ask_status");
    assert!(reply(&mut a, &room, &receipt, "why?").is_err());
    assert!(reply(&mut h, &room, &receipt, "because").is_err());
}

#[test]
fn old_databases_migrate_to_many_replies() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("
        CREATE TABLE events(seq INTEGER PRIMARY KEY AUTOINCREMENT,room TEXT,id TEXT,author TEXT,packet TEXT NOT NULL,delivered INTEGER NOT NULL,reply_to TEXT,UNIQUE(room,id),UNIQUE(room,reply_to));
        CREATE INDEX by_room ON events(room,seq);
    ").unwrap();
    let mut h = State::initialize(db, "Mina").unwrap();
    let mut a = peer("Ada");
    let room = local(&mut h, json!({"op":"invite"}))["room"]
        .as_str()
        .unwrap()
        .to_string();
    invite(&mut h, &mut a, &room);
    let q = local(
        &mut a,
        json!({"op":"send","room":room,"target":h.me,"text":"Docs updated?"}),
    );
    exchange(&mut h, &mut a, &room);
    local(
        &mut h,
        json!({"op":"send","room":room,"kind":"pigeon","text":"Yes","reply_to":q["id"]}),
    );
    // Recreate the table exactly as older releases did, with a gap in the
    // sequence, then reopen.
    h.db.execute_batch("
        CREATE TABLE old_events AS SELECT * FROM events;
        DROP TABLE events;
        CREATE TABLE events(seq INTEGER PRIMARY KEY AUTOINCREMENT,room TEXT,id TEXT,author TEXT,packet TEXT NOT NULL,delivered INTEGER NOT NULL,reply_to TEXT,UNIQUE(room,id),UNIQUE(room,reply_to));
        INSERT INTO events SELECT * FROM old_events;
        DROP TABLE old_events;
        UPDATE sqlite_sequence SET seq=40 WHERE name='events';
        CREATE INDEX by_room ON events(room,seq);
    ").unwrap();
    let before = tail(&mut h, &room);
    let State { db, .. } = h;
    let mut h = State::initialize(db, "Mina").unwrap();
    let schema: String =
        h.db.query_row(
            "SELECT sql FROM sqlite_master WHERE name='events'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!schema.contains("UNIQUE(room,reply_to)"));
    assert_eq!(tail(&mut h, &room), before);
    assert!(
        h.local(
            &json!({"op":"send","room":room,"kind":"pigeon","text":"again","reply_to":q["id"]}),
            0
        )
        .is_err()
    );
    let first = reply(&mut h, &room, &q, "Also the README").unwrap();
    exchange(&mut h, &mut a, &room);
    reply(&mut a, &room, &q, "Thanks both").unwrap();
    exchange(&mut h, &mut a, &room);
    let seq: u64 =
        h.db.query_row(
            "SELECT seq FROM events WHERE id=?",
            [first["id"].as_str().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert!(seq > 40, "sequence numbers are never reused");
    assert_eq!(tail(&mut h, &room).as_array().unwrap().len(), 4);
    // Reopening a migrated database is a no-op.
    let State { db, .. } = h;
    let mut h = State::initialize(db, "Mina").unwrap();
    assert_eq!(tail(&mut h, &room).as_array().unwrap().len(), 4);
}
