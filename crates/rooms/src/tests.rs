use super::*;
use rusqlite::{Connection, params};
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

fn rows(s: &State, table: &str, room: &str) -> u64 {
    let column = if table == "rooms" { "id" } else { "room" };
    s.db.query_row(
        &format!("SELECT COUNT(*) FROM {table} WHERE {column}=?"),
        [room],
        |r| r.get(0),
    )
    .unwrap()
}
fn receipts(s: &State) -> u64 {
    s.db.query_row("SELECT COUNT(*) FROM private_receipts", [], |r| r.get(0))
        .unwrap()
}
fn timed_room(h: &mut State, a: &mut State, ends: &str) -> String {
    let room = local(h, json!({"op":"invite","name":"Sprint","ends":ends}))["room"]
        .as_str()
        .unwrap()
        .to_string();
    invite(h, a, &room);
    room
}

#[test]
fn lifetime_presets_rename_and_extend_reach_members() {
    let (mut h, mut a) = (peer("Host"), peer("Ada"));
    for bad in [json!("1h"), json!(3600), json!("")] {
        assert!(
            h.local(&json!({"op":"invite","ends":bad}), 0).is_err(),
            "{bad}"
        );
    }
    let open = local(&mut h, json!({"op":"invite"}))["room"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        local(&mut h, json!({"op":"members","room":open}))["ends"],
        Value::Null
    );
    // A room created without an end can get one later, counted from now.
    let clock = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    };
    let before = clock();
    let set = local(&mut h, json!({"op":"room_extend","room":open,"ends":"24h"}));
    let set = set["ends"].as_u64().unwrap();
    assert!(set >= before + 24 * 3600 && set <= clock() + 24 * 3600);
    local(
        &mut h,
        json!({"op":"room_extend","room":open,"ends":"none"}),
    );
    assert_eq!(
        local(&mut h, json!({"op":"members","room":open}))["ends"],
        Value::Null
    );
    assert!(
        h.local(&json!({"op":"invite","room":open,"ends":"24h"}), 0)
            .is_err()
    );

    let room = timed_room(&mut h, &mut a, "24h");
    let ends = local(&mut h, json!({"op":"members","room":room}))["ends"]
        .as_u64()
        .unwrap();
    assert!(
        ends > 23 * 3600 + super::db::tests_now() && ends <= 24 * 3600 + super::db::tests_now()
    );
    assert_eq!(
        local(&mut a, json!({"op":"members","room":room}))["ends"],
        ends
    );

    let renamed = local(
        &mut h,
        json!({"op":"room_rename","room":room,"name":"Release"}),
    );
    assert_eq!(renamed["name"], "Release");
    assert!(
        h.local(
            &json!({"op":"room_rename","room":room,"name":"bad\u{202e}"}),
            0
        )
        .is_err()
    );
    let extended = local(&mut h, json!({"op":"room_extend","room":room,"ends":"7d"}));
    assert_eq!(extended["ends"], ends + 7 * 24 * 3600);
    exchange(&mut h, &mut a, &room);
    let seen = local(&mut a, json!({"op":"members","room":room}));
    assert_eq!(seen["name"], "Release");
    assert_eq!(seen["ends"], ends + 7 * 24 * 3600);
    local(
        &mut h,
        json!({"op":"room_extend","room":room,"ends":"none"}),
    );
    exchange(&mut h, &mut a, &room);
    assert_eq!(
        local(&mut a, json!({"op":"members","room":room}))["ends"],
        Value::Null
    );
}

#[test]
fn only_the_host_can_rename_extend_or_end() {
    let (mut h, mut a) = (peer("Host"), peer("Ada"));
    let room = timed_room(&mut h, &mut a, "48h");
    for op in [
        json!({"op":"room_rename","room":room,"name":"Mine now"}),
        json!({"op":"room_extend","room":room,"ends":"7d"}),
        json!({"op":"room_end","room":room}),
    ] {
        assert!(a.local(&op, 0).is_err(), "{op}");
    }
    // The member's local copy changes nothing at the host either.
    a.db.execute(
        "UPDATE rooms SET name='Mine now',ends=NULL WHERE id=?",
        [&room],
    )
    .unwrap();
    exchange(&mut h, &mut a, &room);
    let seen = local(&mut a, json!({"op":"members","room":room}));
    assert_eq!(seen["name"], "Sprint");
    assert!(seen["ends"].is_u64());
    assert_eq!(
        local(&mut h, json!({"op":"members","room":room}))["state"],
        "open"
    );
    // A host cannot leave its own room; it ends it instead.
    assert!(h.local(&json!({"op":"room_leave","room":room}), 0).is_err());
}

#[test]
fn ending_is_final_and_purges_every_copy() {
    let (mut h, mut a, mut b) = (peer("Host"), peer("Ada"), peer("Bo"));
    let room = timed_room(&mut h, &mut a, "none");
    invite(&mut h, &mut b, &room);
    exchange(&mut h, &mut a, &room);
    let q = local(
        &mut a,
        json!({"op":"send","room":room,"text":"tests?","target":b.me}),
    );
    exchange(&mut h, &mut a, &room);
    exchange(&mut h, &mut b, &room);
    local(
        &mut b,
        json!({"op":"send","room":room,"kind":"ask_status","text":"declined","reply_to":q["id"]}),
    );
    exchange(&mut h, &mut b, &room);
    exchange(&mut h, &mut a, &room);
    local(&mut h, json!({"op":"invite","room":room}));
    assert!(receipts(&h) > 0 && receipts(&a) > 0);
    let queued = local(&mut a, json!({"op":"send","room":room,"text":"late"}));
    assert_eq!(queued["delivered"], false);

    let ended = local(&mut h, json!({"op":"room_end","room":room}));
    assert_eq!(ended["state"], "ended");
    assert_eq!(ended["members"], json!([]));
    for table in ["events", "members", "invites"] {
        assert_eq!(rows(&h, table, &room), 0, "host {table}");
    }
    assert_eq!(receipts(&h), 0);
    assert_eq!(rows(&h, "rooms", &room), 1);

    // Queued traffic and plain syncs both get the final answer.
    exchange(&mut h, &mut a, &room);
    exchange(&mut h, &mut b, &room);
    for m in [&mut a, &mut b] {
        assert_eq!(local(m, json!({"op":"rooms"}))[0]["state"], "ended");
        for table in ["events", "members", "invites"] {
            assert_eq!(rows(m, table, &room), 0, "member {table}");
        }
        assert_eq!(receipts(m), 0);
        assert!(m.sync_request(&room).is_err(), "member stops syncing");
        assert!(m.remote_rooms().unwrap().is_empty());
        assert!(
            m.local(&json!({"op":"send","room":room,"text":"again"}), 0)
                .is_err()
        );
    }
    for op in [
        json!({"op":"room_extend","room":room,"ends":"7d"}),
        json!({"op":"room_rename","room":room,"name":"Back"}),
        json!({"op":"room_end","room":room}),
        json!({"op":"invite","room":room}),
        json!({"op":"send","room":room,"text":"after end"}),
    ] {
        assert!(h.local(&op, 0).is_err(), "{op}");
    }
    // A pending invitee and a fresh invite redemption are refused too.
    let mut c = peer("Cy");
    c.db.execute(
        "INSERT INTO rooms(id,name,host,relay,state,nonce,seen) VALUES(?,'Joining…',?,0,'pending',?,1)",
        params![room, h.me, "ab".repeat(32)],
    )
    .unwrap();
    exchange(&mut h, &mut c, &room);
    assert_eq!(local(&mut c, json!({"op":"rooms"}))[0]["state"], "ended");
    assert_eq!(rows(&h, "members", &room), 0);
}

#[test]
fn expiry_is_enforced_by_the_host_clock() {
    let (mut h, mut a) = (peer("Host"), peer("Ada"));
    let room = timed_room(&mut h, &mut a, "24h");
    local(&mut h, json!({"op":"send","room":room,"text":"before"}));
    exchange(&mut h, &mut a, &room);
    // A member with no end time (or a slow clock) still gets refused.
    a.db.execute("UPDATE rooms SET ends=NULL WHERE id=?", [&room])
        .unwrap();
    let late = local(&mut a, json!({"op":"send","room":room,"text":"after end"}));
    h.db.execute("UPDATE rooms SET ends=1 WHERE id=?", [&room])
        .unwrap();
    let req = a.sync_request(&room).unwrap();
    assert_eq!(
        req.post.as_ref().unwrap().message.id,
        late["id"].as_str().unwrap()
    );
    assert!(matches!(h.accept(&a.me, req.clone()), Ok(Response::Ended)));
    assert!(!tail(&mut h, &room).to_string().contains("after end"));
    assert_eq!(rows(&h, "events", &room), 0);
    assert_eq!(local(&mut h, json!({"op":"rooms"}))[0]["state"], "ended");
    assert!(
        h.local(&json!({"op":"room_extend","room":room,"ends":"7d"}), 0)
            .is_err()
    );
    a.sync_apply(&h.me, &req, Response::Ended).unwrap();
    assert_eq!(rows(&a, "events", &room), 0);
    assert_eq!(local(&mut a, json!({"op":"rooms"}))[0]["state"], "ended");
}

#[test]
fn members_stop_at_the_end_and_purge_after_grace() {
    let (mut h, mut a) = (peer("Host"), peer("Ada"));
    let room = timed_room(&mut h, &mut a, "24h");
    local(&mut h, json!({"op":"send","room":room,"text":"hello"}));
    exchange(&mut h, &mut a, &room);
    let t = super::db::tests_now();
    // Past the end by the member's clock: no new posts, data kept briefly in
    // case the host extended it just in time.
    a.db.execute("UPDATE rooms SET ends=? WHERE id=?", params![t - 10, room])
        .unwrap();
    assert!(
        a.local(&json!({"op":"send","room":room,"text":"late"}), 0)
            .is_err()
    );
    assert_eq!(rows(&a, "events", &room), 1);
    exchange(&mut h, &mut a, &room);
    assert!(local(&mut a, json!({"op":"members","room":room}))["ends"].as_u64() > Some(t));
    a.db.execute(
        "UPDATE rooms SET ends=? WHERE id=?",
        params![t - 3600, room],
    )
    .unwrap();
    assert_eq!(local(&mut a, json!({"op":"rooms"}))[0]["state"], "ended");
    assert_eq!(rows(&a, "events", &room), 0);
    assert_eq!(rows(&a, "members", &room), 0);
}

#[test]
fn leaving_tells_the_host_and_deletes_local_data() {
    let (mut h, mut a, mut b) = (peer("Host"), peer("Ada"), peer("Bo"));
    let room = timed_room(&mut h, &mut a, "none");
    invite(&mut h, &mut b, &room);
    local(&mut h, json!({"op":"send","room":room,"text":"hello"}));
    local(&mut a, json!({"op":"send","room":room,"text":"unsent"}));
    exchange(&mut h, &mut b, &room);
    assert!(rows(&a, "events", &room) > 0);

    let left = local(&mut a, json!({"op":"room_leave","room":room}));
    assert_eq!(left["state"], "leaving");
    for table in ["events", "members", "invites"] {
        assert_eq!(rows(&a, table, &room), 0, "{table}");
    }
    assert!(a.local(&json!({"op":"room_leave","room":room}), 0).is_err());
    let req = a.sync_request(&room).unwrap();
    assert!(req.leave && req.post.is_none());
    assert_eq!(a.remote_rooms().unwrap().len(), 1);
    // A leave notice cannot carry a post or come from someone else.
    let mut smuggled = req.clone();
    smuggled.post = Message {
        room: room.clone(),
        id: "cd".repeat(16),
        author: a.me.clone(),
        name: a.name.clone(),
        text: "parting shot".into(),
        at: 1,
        kind: "human".into(),
        target: None,
        reply_to: None,
    }
    .sign(&a.key);
    assert!(smuggled.post.is_some());
    assert!(matches!(h.accept(&a.me, smuggled), Ok(Response::Declined)));
    let stranger = peer("Stranger");
    assert!(matches!(
        h.accept(&stranger.me, req.clone()),
        Ok(Response::Declined)
    ));

    exchange(&mut h, &mut a, &room);
    assert_eq!(local(&mut a, json!({"op":"rooms"}))[0]["state"], "left");
    assert!(a.sync_request(&room).is_err());
    let roster = local(&mut h, json!({"op":"members","room":room}));
    assert!(!roster.to_string().contains(&a.me));
    // A later sync from the departed device is refused.
    a.db.execute("UPDATE rooms SET state='open' WHERE id=?", [&room])
        .unwrap();
    exchange(&mut h, &mut a, &room);
    assert_eq!(local(&mut a, json!({"op":"rooms"}))[0]["state"], "removed");
    exchange(&mut h, &mut b, &room);
    assert_eq!(tail(&mut b, &room).as_array().unwrap().len(), 1);
}

#[test]
fn leaving_without_reaching_the_host_finishes_locally() {
    let (mut h, mut a) = (peer("Host"), peer("Ada"));
    let room = timed_room(&mut h, &mut a, "none");
    local(&mut a, json!({"op":"room_leave","room":room}));
    a.db.execute("UPDATE rooms SET seen=1 WHERE id=?", [&room])
        .unwrap();
    assert_eq!(local(&mut a, json!({"op":"rooms"}))[0]["state"], "left");
    assert!(a.remote_rooms().unwrap().is_empty());
    // A removed member can still drop what it kept.
    let mut b = peer("Bo");
    invite(&mut h, &mut b, &room);
    local(&mut h, json!({"op":"send","room":room,"text":"kept"}));
    exchange(&mut h, &mut b, &room);
    local(&mut h, json!({"op":"remove","room":room,"member":b.me}));
    exchange(&mut h, &mut b, &room);
    assert_eq!(rows(&b, "events", &room), 1);
    assert_eq!(
        local(&mut b, json!({"op":"room_leave","room":room}))["state"],
        "left"
    );
    assert_eq!(rows(&b, "events", &room), 0);
}

#[test]
fn old_room_database_gains_lifetime_column() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE rooms(id TEXT PRIMARY KEY,name TEXT NOT NULL,host TEXT NOT NULL,relay INTEGER NOT NULL,state TEXT NOT NULL,nonce TEXT,cursor INTEGER NOT NULL DEFAULT 0,seen INTEGER NOT NULL DEFAULT 0);
         INSERT INTO rooms VALUES('0123456789abcdef0123456789abcdef','Old','00',0,'open',NULL,0,0);",
    )
    .unwrap();
    let mut s = State::initialize(db, "Ada").unwrap();
    let rooms = local(&mut s, json!({"op":"rooms"}));
    assert_eq!(rooms[0]["name"], "Old");
    assert_eq!(rooms[0]["ends"], Value::Null);
    // Opening again is idempotent.
    let db = std::mem::replace(&mut s.db, Connection::open_in_memory().unwrap());
    let mut s = State::initialize(db, "Ada").unwrap();
    assert_eq!(local(&mut s, json!({"op":"rooms"}))[0]["state"], "offline");
}
