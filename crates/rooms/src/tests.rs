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

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}
fn room_count(s: &State) -> u64 {
    s.db.query_row("SELECT COUNT(*) FROM rooms", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn invites_expire_and_are_declined_like_a_wrong_secret() {
    let (mut h, mut fresh, mut late) = (peer("Host"), peer("Fresh"), peer("Late"));
    let made = local(&mut h, json!({"op":"invite","name":"Sprint","expires":300}));
    let room = made["room"].as_str().unwrap().to_owned();
    let stated = Invite::parse(made["link"].as_str().unwrap()).unwrap();
    assert_eq!(Some(made["expires_at"].as_u64().unwrap()), stated.expires);
    assert!((unix_now() + 299..=unix_now() + 300).contains(&stated.expires.unwrap()));

    // A fresh invite is redeemed.
    local(&mut fresh, json!({"op":"join","link":made["link"]}));
    let req = fresh.sync_request(&room).unwrap();
    assert!(matches!(h.accept(&fresh.me, req), Ok(Response::Pending)));

    // Default lifetime is a day.
    let next = local(&mut h, json!({"op":"invite","room":room}));
    let deadline = next["expires_at"].as_u64().unwrap();
    assert!(
        (unix_now() + INVITE_DEFAULT_SECS - 1..=unix_now() + INVITE_DEFAULT_SECS)
            .contains(&deadline)
    );

    // The host's stored deadline decides, whatever the link says.
    h.db.execute(
        "UPDATE invites SET expires=? WHERE room=?",
        params![unix_now() - 1, room],
    )
    .unwrap();
    local(&mut late, json!({"op":"join","link":next["link"]}));
    let expired = late.sync_request(&room).unwrap();
    let mut wrong = expired.clone();
    wrong.nonce = Some("0".repeat(64));
    let mut stranger = peer("Stranger");
    assert!(matches!(
        h.accept(&stranger.me, wrong),
        Ok(Response::Declined)
    ));
    assert!(matches!(
        h.accept(&late.me, expired.clone()),
        Ok(Response::Declined)
    ));
    exchange(&mut h, &mut late, &room);
    assert_eq!(
        local(&mut late, json!({"op":"rooms"}))[0]["state"],
        "declined"
    );
    // Nothing about the attempt is admitted or recorded as pending.
    let pending = local(&mut h, json!({"op":"members","room":room}))["pending"].clone();
    assert_eq!(pending.as_array().unwrap().len(), 1);
    assert_eq!(pending[0]["id"], fresh.me);

    // Out-of-range or malformed lifetimes are refused before a room exists.
    let before = room_count(&h);
    for bad in [
        json!(299),
        json!(INVITE_MAX_SECS + 1),
        json!("1h"),
        json!(-5),
        json!(1.5),
    ] {
        assert!(
            h.local(&json!({"op":"invite","name":"Bad","expires":bad}), 0)
                .is_err()
        );
    }
    assert_eq!(room_count(&h), before);
    assert!(
        h.local(
            &json!({"op":"invite","room":room,"expires":INVITE_MAX_SECS}),
            0
        )
        .is_ok()
    );
    assert!(
        h.local(
            &json!({"op":"invite","room":room,"expires":INVITE_MIN_SECS}),
            0
        )
        .is_ok()
    );

    // A joiner refuses a link whose stated deadline clearly passed.
    let mut stale = Invite::parse(next["link"].as_str().unwrap()).unwrap();
    stale.expires = Some(unix_now() - INVITE_CLOCK_SKEW_SECS - 1);
    let err = stranger
        .local(&json!({"op":"join","link":stale.link()}), 0)
        .unwrap_err();
    assert_eq!(err.to_string(), INVITE_EXPIRED);
    assert_eq!(room_count(&stranger), 0);
}

#[test]
fn old_schema_invites_gain_a_deadline_and_legacy_links_still_work() {
    let mut h = peer("Host");
    let made = local(&mut h, json!({"op":"invite","name":"Legacy"}));
    let room = made["room"].as_str().unwrap().to_owned();
    // Recreate the table as it was before invites expired.
    h.db.execute_batch(
        "CREATE TABLE old(room TEXT PRIMARY KEY,proof BLOB NOT NULL);
         INSERT INTO old SELECT room,proof FROM invites;
         DROP TABLE invites;
         ALTER TABLE old RENAME TO invites;",
    )
    .unwrap();
    let State { db, .. } = h;
    let h = State::initialize(db, "Host").unwrap();
    let stored: u64 =
        h.db.query_row("SELECT expires FROM invites WHERE room=?", [&room], |r| {
            r.get(0)
        })
        .unwrap();
    assert!(
        (unix_now() + INVITE_DEFAULT_SECS - 1..=unix_now() + INVITE_DEFAULT_SECS).contains(&stored)
    );
    // Reopening an upgraded database changes nothing.
    let State { db, .. } = h;
    let mut h = State::initialize(db, "Host").unwrap();
    let again: u64 =
        h.db.query_row("SELECT expires FROM invites WHERE room=?", [&room], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(again, stored);

    // A link made before expiry existed carries no deadline but still parses
    // and is redeemed while the host's stored deadline holds.
    let mut legacy = Invite::parse(made["link"].as_str().unwrap()).unwrap();
    legacy.expires = None;
    let mut guest = peer("Guest");
    local(&mut guest, json!({"op":"join","link":legacy.link()}));
    let req = guest.sync_request(&room).unwrap();
    assert!(matches!(h.accept(&guest.me, req), Ok(Response::Pending)));

    // The host still enforces its stored deadline for a legacy link.
    let next = local(&mut h, json!({"op":"invite","room":room}));
    let mut legacy = Invite::parse(next["link"].as_str().unwrap()).unwrap();
    legacy.expires = None;
    h.db.execute(
        "UPDATE invites SET expires=? WHERE room=?",
        params![unix_now(), room],
    )
    .unwrap();
    let mut late = peer("Late");
    local(&mut late, json!({"op":"join","link":legacy.link()}));
    let req = late.sync_request(&room).unwrap();
    assert!(matches!(h.accept(&late.me, req), Ok(Response::Declined)));
}
