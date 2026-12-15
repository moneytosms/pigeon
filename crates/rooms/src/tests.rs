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

#[test]
fn owner_relays_travel_in_invites_and_joiners_follow_them() {
    let (mut h, mut g) = (peer("Host"), peer("Guest"));
    // Built-ins by default: the link has no relays field, as before.
    let settings = local(&mut h, json!({"op":"relays"}));
    assert_eq!(settings["custom"], false);
    assert_eq!(settings["relay_only"], true);
    assert_eq!(settings["active"].as_array().unwrap().len(), RELAYS.len());
    let plain = local(&mut h, json!({"op":"invite","name":"Plain"}));
    let parsed = Invite::parse(plain["link"].as_str().unwrap()).unwrap();
    assert!(parsed.relays.is_none());

    for url in [
        "HTTPS://Relay.Example.org",
        "https://backup.example.net:8443",
    ] {
        local(&mut h, json!({"op":"relays_set","add":url}));
    }
    let own = json!([
        "https://relay.example.org/",
        "https://backup.example.net:8443/"
    ]);
    assert_eq!(local(&mut h, json!({"op":"relays"}))["relays"], own);
    // Home relay index 1 in the custom list, as the network loop would report.
    let link = h.local(&json!({"op":"invite","name":"Custom"}), 1).unwrap();
    let invite = Invite::parse(link["link"].as_str().unwrap()).unwrap();
    assert_eq!(json!(invite.relays), own);
    assert_eq!(invite.relay, 1);
    // A stale index beyond the list falls back to the first relay.
    let stale = h.local(&json!({"op":"invite","name":"Stale"}), 3).unwrap();
    assert_eq!(
        Invite::parse(stale["link"].as_str().unwrap())
            .unwrap()
            .relay,
        0
    );

    local(&mut g, json!({"op":"join","link":link["link"]}));
    local(&mut g, json!({"op":"join","link":plain["link"]}));
    let mut rooms = g.remote_rooms().unwrap();
    rooms.sort_by_key(|(id, ..)| id != &invite.room);
    assert_eq!(
        rooms[0].2,
        vec![
            "https://backup.example.net:8443/".to_string(),
            "https://relay.example.org/".to_string()
        ]
    );
    // The built-in room keeps rotating through the built-ins.
    assert_eq!(rooms[1].2.len(), RELAYS.len());
    assert!(rooms[1].2.iter().all(|u| RELAYS.contains(&u.as_str())));
}

#[test]
fn relay_settings_reject_bad_input_and_persist() {
    let dir = tempfile::tempdir().unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let p = dir.path().canonicalize().unwrap();
    let mut h = State::open(&p, "Alice").unwrap();
    for bad in [
        json!({"op":"relays_set","add":"http://relay.example.org"}),
        json!({"op":"relays_set","add":"https://user:pw@relay.example.org"}),
        json!({"op":"relays_set","add":"https://relay.example.org/path"}),
        json!({"op":"relays_set","add":"https://relay.example.org?x=1"}),
        json!({"op":"relays_set","add":format!("https://{}.example.org", "a".repeat(60))}),
        json!({"op":"relays_set","add":42}),
        json!({"op":"relays_set","remove":"https://never.example.org"}),
        json!({"op":"relays_set","relay_only":"no"}),
        json!({"op":"relays_set"}),
        json!({"op":"relays_set","add":"https://a.example.org","relay_only":false}),
        json!({"op":"relays_set","relays":["https://a.example.org","https://a.example.org"]}),
        json!({"op":"relays_set","relays":(0..5).map(|n| format!("https://r{n}.example.org")).collect::<Vec<_>>()}),
    ] {
        assert!(h.local(&bad, 0).is_err(), "{bad}");
    }
    for n in 0..MAX_RELAYS {
        local(
            &mut h,
            json!({"op":"relays_set","add":format!("https://r{n}.example.org")}),
        );
    }
    assert!(
        h.local(
            &json!({"op":"relays_set","add":"https://r9.example.org"}),
            0
        )
        .is_err()
    );
    local(
        &mut h,
        json!({"op":"relays_set","remove":"https://r0.example.org/"}),
    );
    local(&mut h, json!({"op":"relays_set","relay_only":false}));
    drop(h);
    let mut h = State::open(&p, "Alice").unwrap();
    let settings = local(&mut h, json!({"op":"relays"}));
    assert_eq!(settings["relays"].as_array().unwrap().len(), MAX_RELAYS - 1);
    assert_eq!(settings["relay_only"], false);
    assert!(!h.relay_only().unwrap());
    // Clearing the list returns to the built-ins.
    let cleared = local(&mut h, json!({"op":"relays_set","relays":[]}));
    assert_eq!(cleared["custom"], false);
    assert_eq!(cleared["active"][0], RELAYS[0]);
}

#[test]
fn old_room_database_gains_relay_column() {
    let db = Connection::open_in_memory().unwrap();
    // Schema as shipped before self-hosted relays.
    db.execute_batch(
        "CREATE TABLE rooms(id TEXT PRIMARY KEY,name TEXT NOT NULL,host TEXT NOT NULL,relay INTEGER NOT NULL,state TEXT NOT NULL,nonce TEXT,cursor INTEGER NOT NULL DEFAULT 0,seen INTEGER NOT NULL DEFAULT 0);",
    )
    .unwrap();
    let host = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
    db.execute(
        "INSERT INTO rooms(id,name,host,relay,state) VALUES(?,'Old',?,2,'open')",
        params![&"ab".repeat(16), host],
    )
    .unwrap();
    let mut s = State::initialize(db, "Ada").unwrap();
    let rooms = s.remote_rooms().unwrap();
    assert_eq!(rooms.len(), 1);
    assert_eq!(rooms[0].2[0], RELAYS[2]);
    assert_eq!(local(&mut s, json!({"op":"relays"}))["relays"], json!([]));
    // Opening again is a no-op for the migration.
    let db = std::mem::replace(&mut s.db, Connection::open_in_memory().unwrap());
    assert!(State::initialize(db, "Ada").is_ok());
}
