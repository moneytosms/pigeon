use super::*;
use rusqlite::{Connection, params};
fn no_store() -> Result<Box<dyn pigeon_keychain::Store>, pigeon_keychain::Error> {
    Err(pigeon_keychain::Error::Unavailable("tests".into()))
}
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
fn presence_syncs_only_with_capable_peers() {
    let (mut host, mut ada) = (peer("Host"), peer("Ada"));
    let link = local(&mut host, json!({"op":"invite"}));
    let room = link["room"].as_str().unwrap();
    invite(&mut host, &mut ada, room);
    local(
        &mut host,
        json!({"op":"presence_set","presence":{"status":"Reading","mode":"auto","working":true}}),
    );
    local(
        &mut ada,
        json!({"op":"presence_set","presence":{"status":"Away","mode":"dnd","working":false}}),
    );
    exchange(&mut host, &mut ada, room);
    let host_view = local(&mut host, json!({"op":"members","room":room}));
    let ada_view = local(&mut ada, json!({"op":"members","room":room}));
    assert_eq!(
        host_view["members"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["name"] == "Ada")
            .unwrap()["presence"]["mode"],
        "dnd"
    );
    let p = &ada_view["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == "Host")
        .unwrap()["presence"];
    assert_eq!(p["status"], "Reading");
    assert_eq!(p["working"], true);
    let mut old = ada.sync_request(room).unwrap();
    old.protocol = Some(3);
    old.presence = None;
    let response = host.accept(&ada.me, old).unwrap();
    let json = serde_json::to_value(response).unwrap();
    assert!(json.get("presence").is_none());
    let host_view = local(&mut host, json!({"op":"members","room":room}));
    assert!(
        host_view["members"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["name"] == "Ada")
            .unwrap()
            .get("presence")
            .is_none()
    );
    assert!(
        host.local(
            &json!({"op":"presence_set","presence":{"status":"x\ny","mode":"dnd","working":false}}),
            0
        )
        .is_err()
    );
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
    let mut h = State::open(&p, "Alice", false, &no_store).unwrap();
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
    let mut h = State::open(&p, "Alice", false, &no_store).unwrap();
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

fn room_of(h: &mut State, guest: &mut State) -> String {
    let link = local(h, json!({"op":"invite","name":"Sprint"}));
    let room = link["room"].as_str().unwrap().to_owned();
    invite(h, guest, &room);
    room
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
fn an_older_joiner_is_told_to_update_and_both_sides_say_so() {
    let (mut h, mut a) = (peer("Meera"), peer("Ada"));
    let room = room_of(&mut h, &mut a);
    // Ada's request claims a protocol the host no longer serves.
    let mut req = a.sync_request(&room).unwrap();
    assert_eq!(req.protocol, Some(PROTOCOL));
    req.protocol = Some(MIN_PROTOCOL - 1);
    let reply = h.accept(&a.me, req.clone()).unwrap();
    let Response::UpdateRequired { protocol, app } = &reply else {
        panic!("expected an update notice");
    };
    assert_eq!((*protocol, app.as_str()), (PROTOCOL, APP_VERSION));
    let members = local(&mut h, json!({"op":"members","room":room}));
    let ada = members["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == a.me)
        .unwrap();
    assert_eq!(ada["outdated"], true);
    // The joiner records it and stops; the room is kept for after an update.
    assert!(a.sync_apply(&h.me, &req, reply).is_err());
    let mine = local(&mut a, json!({"op":"members","room":room}));
    assert_eq!(mine["compat"], "update_required");
    assert_eq!(mine["state"], "open");
    // A request with no protocol at all is from a pre-protocol build.
    let mut bare = a.sync_request(&room).unwrap();
    bare.protocol = None;
    bare.app = None;
    assert!(matches!(
        h.accept(&a.me, bare),
        Ok(Response::UpdateRequired { .. })
    ));
    // After updating, a normal exchange clears both marks.
    exchange(&mut h, &mut a, &room);
    assert!(
        local(&mut a, json!({"op":"members","room":room}))
            .get("compat")
            .is_none()
    );
    let members = local(&mut h, json!({"op":"members","room":room}));
    assert!(
        members["members"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m.get("outdated").is_none())
    );
}

#[test]
fn update_hint_tracks_only_newer_releases_from_real_peers() {
    let (mut h, mut a) = (peer("Meera"), peer("Ada"));
    let room = room_of(&mut h, &mut a);
    assert_eq!(a.update_hint(), None);
    let mut answer = |a: &mut State, app: &str, protocol: u32| {
        let req = a.sync_request(&room).unwrap();
        let mut reply = h.accept(&a.me, req.clone()).unwrap();
        if let Response::Open {
            app: a_,
            protocol: p,
            ..
        } = &mut reply
        {
            *a_ = Some(app.into());
            *p = Some(protocol);
        }
        a.sync_apply(&h.me, &req, reply).unwrap();
    };
    // Same or older releases and malformed strings change nothing.
    for (app, protocol) in [
        (APP_VERSION, PROTOCOL),
        ("0.1.0", PROTOCOL + 5),
        ("latest", 99),
    ] {
        answer(&mut a, app, protocol);
        assert_eq!(a.update_hint(), None, "{app}");
    }
    let long = format!("1.0.0-{}", "a".repeat(40));
    answer(&mut a, &long, 9);
    assert_eq!(a.update_hint(), None);
    // A newer release is exposed, and kept until something newer arrives.
    answer(&mut a, "99.0.0", PROTOCOL + 1);
    let hint = a.update_hint().unwrap();
    assert_eq!(
        (hint["app"].as_str(), hint["protocol"].as_u64()),
        (Some("99.0.0"), Some(u64::from(PROTOCOL) + 1))
    );
    assert!(hint["seen"].as_u64().unwrap() > 0);
    answer(&mut a, "98.0.0", PROTOCOL + 7);
    assert_eq!(a.update_hint().unwrap()["app"], "99.0.0");
    answer(&mut a, "99.0.0", PROTOCOL + 2);
    assert_eq!(a.update_hint().unwrap()["protocol"], PROTOCOL + 2);
    // Persisted: a reopened profile still knows.
    let reopened = State::initialize(
        std::mem::replace(&mut a.db, Connection::open_in_memory().unwrap()),
        "Ada",
    )
    .unwrap();
    assert_eq!(reopened.update_hint().unwrap()["app"], "99.0.0");

    // Host side: only admitted or pending members count, not strangers.
    let stranger = peer("Eve");
    let req = Request {
        presence: None,
        room: room.clone(),
        name: "Eve".into(),
        guest: false,
        nonce: None,
        after: 0,
        post: None,
        protocol: Some(PROTOCOL),
        app: Some("50.0.0".into()),
        relay: None,
        channels: None,
        board: None,
        boards: None,
        leave: false,
    };
    assert!(matches!(
        h.accept(&stranger.me, req),
        Ok(Response::Declined)
    ));
    assert_eq!(h.update_hint(), None);
    let mut b = peer("Ivy");
    invite(&mut h, &mut b, &room);
    let mut req = b.sync_request(&room).unwrap();
    req.app = Some("50.0.0".into());
    h.accept(&b.me, req).unwrap();
    assert_eq!(h.update_hint().unwrap()["app"], "50.0.0");
}

#[test]
fn an_invite_from_a_newer_pigeon_asks_for_an_update() {
    let (mut h, mut a) = (peer("Meera"), peer("Ada"));
    let link = local(&mut h, json!({"op":"invite","name":"Sprint"}));
    let link = link["link"].as_str().unwrap();
    let mut invite = Invite::parse(link).unwrap();
    assert_eq!(invite.protocol, Some(PROTOCOL));
    invite.protocol = Some(PROTOCOL + 1);
    let err = a
        .local(&json!({"op":"join","link":invite.link()}), 0)
        .unwrap_err();
    assert_eq!(err.to_string(), db::NEEDS_UPDATE);
    let err = a
        .local(&json!({"op":"join","link":"not a link"}), 0)
        .unwrap_err();
    assert_eq!(err.to_string(), "invalid invite");
    assert_eq!(local(&mut a, json!({"op":"rooms"})), json!([]));
}

#[test]
fn a_database_from_before_protocol_checks_opens_and_works() {
    // The exact schema shipped before this change, with a joined room.
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("
        CREATE TABLE identity(id INTEGER PRIMARY KEY CHECK(id=1),seed BLOB NOT NULL);
        CREATE TABLE rooms(id TEXT PRIMARY KEY,name TEXT NOT NULL,host TEXT NOT NULL,relay INTEGER NOT NULL,state TEXT NOT NULL,nonce TEXT,cursor INTEGER NOT NULL DEFAULT 0,seen INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE members(room TEXT,device TEXT,name TEXT NOT NULL,guest INTEGER NOT NULL,seen INTEGER NOT NULL,state TEXT NOT NULL,first_seq INTEGER NOT NULL DEFAULT 0,PRIMARY KEY(room,device));
        CREATE TABLE invites(room TEXT PRIMARY KEY,proof BLOB NOT NULL);
        CREATE TABLE events(seq INTEGER PRIMARY KEY AUTOINCREMENT,room TEXT,id TEXT,author TEXT,packet TEXT NOT NULL,delivered INTEGER NOT NULL,reply_to TEXT,UNIQUE(room,id),UNIQUE(room,reply_to));
        CREATE TABLE private_receipts(seq INTEGER PRIMARY KEY,recipient TEXT NOT NULL);
        INSERT INTO identity VALUES(1,zeroblob(32));
    ").unwrap();
    let mut h = peer("Meera");
    let link = local(&mut h, json!({"op":"invite","name":"Sprint"}));
    let room = link["room"].as_str().unwrap();
    db.execute(
        "INSERT INTO rooms(id,name,host,relay,state) VALUES(?,'Sprint',?,0,'pending')",
        rusqlite::params![room, h.me],
    )
    .unwrap();
    let mut a = State::initialize(db, "Ada").unwrap();
    assert_eq!(a.update_hint(), None);
    assert!(
        local(&mut a, json!({"op":"rooms"}))[0]
            .get("compat")
            .is_none()
    );
    a.host_outdated(room, &h.me).unwrap();
    assert_eq!(
        local(&mut a, json!({"op":"rooms"}))[0]["compat"],
        "host_outdated"
    );
}

#[test]
fn unread_counts_follow_a_private_cursor_that_never_moves_back() {
    let (mut h, mut a) = (peer("Meera"), peer("Ada"));
    let made = local(&mut h, json!({"op":"invite","name":"Sprint"}));
    let room = made["room"].as_str().unwrap().to_owned();
    invite(&mut h, &mut a, &room);
    let count = |s: &mut State| {
        let v = local(s, json!({"op":"members","room":room}));
        (
            v["unread"].clone(),
            v["mentions"].clone(),
            v["first_unread"].clone(),
        )
    };
    assert_eq!(count(&mut h), (json!(0), json!(0), Value::Null));
    local(&mut h, json!({"op":"send","room":room,"text":"mine"}));
    assert_eq!(count(&mut h).0, json!(0), "own messages are never unread");
    let first = local(&mut a, json!({"op":"send","room":room,"text":"hello"}));
    exchange(&mut h, &mut a, &room);
    local(
        &mut a,
        json!({"op":"send","room":room,"target":h.me,"text":"ready?"}),
    );
    exchange(&mut h, &mut a, &room);
    assert_eq!(count(&mut h), (json!(2), json!(1), first["id"].clone()));
    let listed = local(&mut h, json!({"op":"rooms"}));
    assert_eq!(listed[0]["unread"], 2);
    assert_eq!(listed[0]["mentions"], 1);
    exchange(&mut h, &mut a, &room);
    let hosts = tail(&mut a, &room)
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["text"] == "mine")
        .unwrap()["id"]
        .clone();
    assert_eq!(count(&mut a), (json!(1), json!(0), hosts));

    let partial = local(
        &mut h,
        json!({"op":"read","room":room,"through":first["id"]}),
    );
    assert_eq!(
        (partial["unread"].clone(), partial["mentions"].clone()),
        (json!(1), json!(1))
    );
    let all = local(&mut h, json!({"op":"read","room":room}));
    assert_eq!(all["unread"], 0);
    assert_eq!(all["first_unread"], Value::Null);
    let back = local(
        &mut h,
        json!({"op":"read","room":room,"through":first["id"]}),
    );
    assert_eq!(back["unread"], 0, "the cursor never moves backwards");
    assert!(
        h.local(&json!({"op":"read","room":room,"through":"missing"}), 0)
            .is_err()
    );
    assert!(h.local(&json!({"op":"read","room":"unknown"}), 0).is_err());
    let other = local(&mut h, json!({"op":"invite","name":"Other"}));
    assert!(
        h.local(
            &json!({"op":"read","room":other["room"],"through":first["id"]}),
            0
        )
        .is_err(),
        "a message from another room is refused"
    );
    assert_eq!(
        count(&mut a).0,
        json!(1),
        "each device keeps its own cursor"
    );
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
fn upgraded_history_starts_read() {
    let (mut h, mut a) = (peer("Meera"), peer("Ada"));
    let made = local(&mut h, json!({"op":"invite","name":"Sprint"}));
    let room = made["room"].as_str().unwrap().to_owned();
    invite(&mut h, &mut a, &room);
    local(&mut a, json!({"op":"send","room":room,"text":"old news"}));
    exchange(&mut h, &mut a, &room);
    h.db.execute_batch("DROP TABLE reads").unwrap();
    let State { db, .. } = h;
    let mut h = State::initialize(db, "Meera").unwrap();
    let summary = local(&mut h, json!({"op":"members","room":room}));
    assert_eq!(summary["unread"], 0);
    local(&mut a, json!({"op":"send","room":room,"text":"new"}));
    exchange(&mut h, &mut a, &room);
    assert_eq!(
        local(&mut h, json!({"op":"members","room":room}))["unread"],
        1
    );
}

#[test]
fn search_matches_every_word_across_rooms_and_hides_private_receipts() {
    let (mut h, mut g) = (peer("Host"), peer("Mira"));
    let first = local(&mut h, json!({"op":"invite","name":"Design"}))["room"]
        .as_str()
        .unwrap()
        .to_owned();
    invite(&mut h, &mut g, &first);
    let second = local(&mut h, json!({"op":"invite","name":"Ops"}))["room"]
        .as_str()
        .unwrap()
        .to_owned();
    local(
        &mut h,
        json!({"op":"send","room":first,"text":"Lunch on Friday?"}),
    );
    local(
        &mut g,
        json!({"op":"send","room":first,"text":"friday works, 50% sure"}),
    );
    exchange(&mut h, &mut g, &first);
    local(
        &mut h,
        json!({"op":"send","room":second,"text":"Deploy FRIDAY night"}),
    );
    local(
        &mut h,
        json!({"op":"send","room":second,"text":"secret receipt friday"}),
    );
    let seq: i64 =
        h.db.query_row("SELECT MAX(seq) FROM events", [], |r| r.get(0))
            .unwrap();
    h.db.execute(
        "INSERT INTO private_receipts(seq,recipient) VALUES(?,?)",
        rusqlite::params![seq, "someone-else"],
    )
    .unwrap();
    let find = |s: &mut State, q: Value| -> Vec<(String, String)> {
        local(s, q)
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                (
                    m["text"].as_str().unwrap().to_owned(),
                    m["room_name"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    };
    let all = find(&mut h, json!({"op":"search","query":"Friday"}));
    assert_eq!(all.len(), 3, "{all:?}");
    assert_eq!(all[0], ("Deploy FRIDAY night".into(), "Ops".into()));
    assert!(!all.iter().any(|(t, _)| t.contains("secret")));
    assert_eq!(
        find(&mut h, json!({"op":"search","query":"friday mira"})),
        [("friday works, 50% sure".to_owned(), "Design".to_owned())]
    );
    assert_eq!(
        find(&mut h, json!({"op":"search","query":"friday","room":first})).len(),
        2
    );
    assert_eq!(find(&mut h, json!({"op":"search","query":"50%"})).len(), 1);
    assert!(find(&mut h, json!({"op":"search","query":"5_%"})).is_empty());
    assert_eq!(
        find(&mut h, json!({"op":"search","query":"friday","limit":1})).len(),
        1
    );
    // The guest only sees the room it joined.
    assert_eq!(
        find(&mut g, json!({"op":"search","query":"friday"})).len(),
        2
    );
    for bad in [
        json!({"op":"search","query":""}),
        json!({"op":"search","query":"   "}),
        json!({"op":"search"}),
        json!({"op":"search","query":"x".repeat(201)}),
        json!({"op":"search","query":"friday","room":"missing"}),
    ] {
        assert!(h.local(&bad, 0).is_err(), "{bad}");
    }
}
#[test]
fn search_stays_quick_over_ten_thousand_messages() {
    let mut h = peer("Host");
    let room = local(&mut h, json!({"op":"invite","name":"Busy"}))["room"]
        .as_str()
        .unwrap()
        .to_owned();
    local(&mut h, json!({"op":"send","room":room,"text":"seed"}));
    // Copy the one signed message 10,000 times with new IDs and text. Search
    // reads stored packets without re-checking signatures, so this is enough
    // to measure it without signing every message.
    h.db.execute(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<10000)
         INSERT INTO events(room,id,author,packet,delivered)
         SELECT e.room, printf('m%05d',n.i), e.author,
                json_set(e.packet,'$.message.id',printf('m%05d',n.i),'$.message.text',
                    CASE WHEN n.i % 1000 = 0 THEN 'needle ' || n.i ELSE 'message ' || n.i END),
                1
         FROM n, events e WHERE e.room=?",
        [&room],
    )
    .unwrap();
    let start = std::time::Instant::now();
    let hits = local(&mut h, json!({"op":"search","query":"needle","limit":50}));
    let missing = local(&mut h, json!({"op":"search","query":"nowhere"}));
    let took = start.elapsed();
    assert_eq!(hits.as_array().unwrap().len(), 10);
    assert_eq!(hits[0]["text"], "needle 10000");
    assert!(missing.as_array().unwrap().is_empty());
    assert!(
        took < std::time::Duration::from_secs(2),
        "search took {took:?}"
    );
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
        "UPDATE invite_tokens SET expires=? WHERE room=?",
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
        "CREATE TABLE invites(room TEXT PRIMARY KEY,proof BLOB NOT NULL);
         INSERT INTO invites SELECT room,proof FROM invite_tokens;
         DELETE FROM invite_tokens;",
    )
    .unwrap();
    let State { db, .. } = h;
    let h = State::initialize(db, "Host").unwrap();
    let stored: u64 =
        h.db.query_row(
            "SELECT expires FROM invite_tokens WHERE room=?",
            [&room],
            |r| r.get(0),
        )
        .unwrap();
    assert!(
        (unix_now() + INVITE_DEFAULT_SECS - 1..=unix_now() + INVITE_DEFAULT_SECS).contains(&stored)
    );
    // Reopening an upgraded database changes nothing.
    let State { db, .. } = h;
    let mut h = State::initialize(db, "Host").unwrap();
    let again: u64 =
        h.db.query_row(
            "SELECT expires FROM invite_tokens WHERE room=?",
            [&room],
            |r| r.get(0),
        )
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
        "UPDATE invite_tokens SET expires=? WHERE room=?",
        params![unix_now(), room],
    )
    .unwrap();
    let mut late = peer("Late");
    local(&mut late, json!({"op":"join","link":legacy.link()}));
    let req = late.sync_request(&room).unwrap();
    assert!(matches!(h.accept(&late.me, req), Ok(Response::Declined)));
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
    for table in ["events", "members", "invite_tokens"] {
        assert_eq!(rows(&h, table, &room), 0, "host {table}");
    }
    assert_eq!(receipts(&h), 0);
    assert_eq!(rows(&h, "rooms", &room), 1);

    // Queued traffic and plain syncs both get the final answer.
    exchange(&mut h, &mut a, &room);
    exchange(&mut h, &mut b, &room);
    for m in [&mut a, &mut b] {
        assert_eq!(local(m, json!({"op":"rooms"}))[0]["state"], "ended");
        for table in ["events", "members", "invite_tokens"] {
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
    for table in ["events", "members", "invite_tokens"] {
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
        channel: None,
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
            channel: None,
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
        channel: None,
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

/// The owner's pigeon decides per channel (local mute) from this field.
#[test]
fn targeted_questions_carry_their_channel() {
    let (mut host, mut guest) = (peer("Host"), peer("Guest"));
    let room = local(&mut host, json!({"op":"invite"}))["room"]
        .as_str()
        .unwrap()
        .to_string();
    let web = local(
        &mut host,
        json!({"op":"channel_create","room":room,"name":"web"}),
    );
    invite(&mut host, &mut guest, &room);
    exchange(&mut host, &mut guest, &room);
    let general = local(
        &mut guest,
        json!({"op":"send","room":room,"text":"General?","target":host.me}),
    );
    let scoped = local(
        &mut guest,
        json!({"op":"send","room":room,"channel":"web","text":"Web?","target":host.me}),
    );
    exchange(&mut host, &mut guest, &room);
    exchange(&mut host, &mut guest, &room);
    let rows = local(
        &mut host,
        json!({"op":"targeted_asks","room":room,"from":general["at"],"through":scoped["at"]}),
    );
    let channels = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["id"].clone(), r["channel"].clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        channels,
        [
            (general["id"].clone(), json!(room)),
            (scoped["id"].clone(), web["id"].clone())
        ]
    );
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
        presence: None,
        name,
        members,
        events,
        accepted,
        protocol: None,
        app: None,
        roster: None,
        ends: None,
        channels: Some(forged),
        boards: Vec::new(),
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
    let mut h = State::open(&p, "Alice", false, &no_store).unwrap();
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
    let mut h = State::open(&p, "Alice", false, &no_store).unwrap();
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
#[test]
fn joining_twice_or_with_a_fresh_link_answers_with_where_you_stand() {
    let (mut h, mut a) = (peer("Meera"), peer("Ada"));
    let first = local(&mut h, json!({"op":"invite"}));
    let room = first["room"].as_str().unwrap().to_owned();
    assert_eq!(
        local(&mut h, json!({"op":"members","room":room}))["name"],
        "Meera's room"
    );
    let pasted = format!("Here you go: <{}>.", first["link"].as_str().unwrap());
    assert_eq!(
        local(&mut a, json!({"op":"join","link":pasted}))["state"],
        "pending"
    );
    assert_eq!(
        local(&mut a, json!({"op":"join","link":first["link"]}))["state"],
        "pending"
    );
    // The host made a new link, which replaces the first; the joiner uses it.
    let fresh = local(&mut h, json!({"op":"invite","room":room}));
    assert_eq!(
        local(&mut a, json!({"op":"join","link":fresh["link"]}))["state"],
        "pending"
    );
    exchange(&mut h, &mut a, &room);
    local(&mut h, json!({"op":"approve","room":room,"member":a.me}));
    exchange(&mut h, &mut a, &room);
    let again = local(&mut a, json!({"op":"join","link":fresh["link"]}));
    assert_eq!(again["state"], "open");
    assert_eq!(
        local(&mut a, json!({"op":"rooms"}))
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn every_unused_invite_link_stays_valid() {
    let (mut h, mut a, mut b) = (peer("Meera"), peer("Ada"), peer("Ivy"));
    let first = local(&mut h, json!({"op":"invite","name":"Trio"}));
    let room = first["room"].as_str().unwrap();
    let second = local(&mut h, json!({"op":"invite","room":room}));
    local(&mut a, json!({"op":"join","link":first["link"]}));
    local(&mut b, json!({"op":"join","link":second["link"]}));
    exchange(&mut h, &mut a, room);
    exchange(&mut h, &mut b, room);
    assert_eq!(local(&mut a, json!({"op":"rooms"}))[0]["state"], "pending");
    assert_eq!(local(&mut b, json!({"op":"rooms"}))[0]["state"], "pending");
    // A used link stays used.
    let mut c = peer("Chen");
    local(&mut c, json!({"op":"join","link":first["link"]}));
    exchange(&mut h, &mut c, room);
    assert_eq!(local(&mut c, json!({"op":"rooms"}))[0]["state"], "declined");
}

#[test]
fn old_invite_links_expire_past_the_cap() {
    let (mut h, mut a) = (peer("Meera"), peer("Ada"));
    let oldest = local(&mut h, json!({"op":"invite","name":"Busy"}));
    let room = oldest["room"].as_str().unwrap();
    for _ in 0..crate::db::MAX_OPEN_INVITES {
        local(&mut h, json!({"op":"invite","room":room}));
    }
    local(&mut a, json!({"op":"join","link":oldest["link"]}));
    exchange(&mut h, &mut a, room);
    assert_eq!(local(&mut a, json!({"op":"rooms"}))[0]["state"], "declined");
}

#[test]
fn refused_device_can_ask_again_with_a_fresh_link() {
    let (mut h, mut a) = (peer("Meera"), peer("Ada"));
    let link = local(&mut h, json!({"op":"invite","name":"Sprint"}));
    let room = link["room"].as_str().unwrap();
    local(&mut a, json!({"op":"join","link":link["link"]}));
    exchange(&mut h, &mut a, room);
    local(&mut h, json!({"op":"decline","room":room,"member":a.me}));
    exchange(&mut h, &mut a, room);
    assert_eq!(local(&mut a, json!({"op":"rooms"}))[0]["state"], "declined");
    // The old link can't be replayed, and polling without one stays refused.
    assert!(
        a.local(&json!({"op":"join","link":link["link"]}), 0)
            .is_ok()
    );
    exchange(&mut h, &mut a, room);
    assert_eq!(local(&mut a, json!({"op":"rooms"}))[0]["state"], "declined");
    local(&mut h, json!({"op":"send","room":room,"text":"while away"}));
    // A fresh link puts the device back in the queue, not straight in.
    let fresh = local(&mut h, json!({"op":"invite","room":room}));
    local(&mut a, json!({"op":"join","link":fresh["link"]}));
    exchange(&mut h, &mut a, room);
    assert_eq!(local(&mut a, json!({"op":"rooms"}))[0]["state"], "pending");
    assert!(
        a.local(&json!({"op":"send","room":room,"text":"too early"}), 0)
            .is_err()
    );
    local(&mut h, json!({"op":"approve","room":room,"member":a.me}));
    exchange(&mut h, &mut a, room);
    assert_eq!(local(&mut a, json!({"op":"rooms"}))[0]["state"], "open");
    assert_eq!(tail(&mut a, room), json!([]));
    // Removal works the same way.
    local(&mut h, json!({"op":"remove","room":room,"member":a.me}));
    exchange(&mut h, &mut a, room);
    assert_eq!(local(&mut a, json!({"op":"rooms"}))[0]["state"], "removed");
    let again = local(&mut h, json!({"op":"invite","room":room}));
    local(&mut a, json!({"op":"join","link":again["link"]}));
    exchange(&mut h, &mut a, room);
    assert_eq!(local(&mut a, json!({"op":"rooms"}))[0]["state"], "pending");
    // An open member can't join the same room twice: a second link only
    // answers where they stand, and the spare link stays unused.
    let mut b = peer("Ivy");
    invite(&mut h, &mut b, room);
    let spare = local(&mut h, json!({"op":"invite","room":room}));
    let again = local(&mut b, json!({"op":"join","link":spare["link"]}));
    assert_eq!(again["state"], "open");
    exchange(&mut h, &mut b, room);
    assert_eq!(local(&mut b, json!({"op":"rooms"}))[0]["state"], "open");
}

#[test]
fn single_invite_table_migrates() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE invites(room TEXT PRIMARY KEY,proof BLOB NOT NULL);
         INSERT INTO invites VALUES('r',x'00');",
    )
    .unwrap();
    let s = State::initialize(db, "Meera").unwrap();
    let n: i64 =
        s.db.query_row(
            "SELECT COUNT(*) FROM invite_tokens WHERE room='r'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 1);
}
