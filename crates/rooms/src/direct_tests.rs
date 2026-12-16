//! Direct member delivery while the host is away (issue #24).
use super::*;
use crate::db::now;
use rusqlite::{Connection, params};

fn device(name: &str) -> State {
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
fn admit(h: &mut State, c: &mut State, room: &str) {
    let link = local(h, json!({"op":"invite","room":room}));
    local(c, json!({"op":"join","link":link["link"]}));
    exchange(h, c, room);
    local(h, json!({"op":"approve","room":room,"member":c.me}));
    exchange(h, c, room);
}
/// A room with the host and the given members, everyone on the newest roster.
fn room(h: &mut State, members: &mut [&mut State]) -> String {
    let id = local(h, json!({"op":"invite","name":"Sprint"}))["room"]
        .as_str()
        .unwrap()
        .to_owned();
    for m in members.iter_mut() {
        admit(h, m, &id);
    }
    for m in members.iter_mut() {
        exchange(h, m, &id);
    }
    id
}
/// The host's daemon stops answering: the member's last reply is old.
fn host_away(s: &State, room: &str) {
    s.db.execute("UPDATE rooms SET seen=0 WHERE id=?", [room])
        .unwrap();
}
fn push(from: &mut State, to: &mut State, room: &str) -> PeerResponse {
    let req = from.peer_request(room, &to.me).unwrap();
    let reply = to.peer_accept(&from.me, req.clone()).unwrap();
    from.peer_apply(&to.me, &req, reply.clone()).unwrap();
    reply
}
fn count(s: &mut State, room: &str, text: &str) -> usize {
    local(s, json!({"op":"tail","room":room}))
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["text"] == text)
        .count()
}
fn packet(s: &State, id: &Value) -> Signed {
    let raw: String =
        s.db.query_row(
            "SELECT packet FROM events WHERE id=?",
            [id.as_str().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    serde_json::from_str(&raw).unwrap()
}
fn roster(s: &State, room: &str) -> SignedRoster {
    State::roster_of(&s.db, room).unwrap().unwrap()
}
fn summary(s: &mut State, room: &str) -> Value {
    local(s, json!({"op":"members","room":room}))
}

#[test]
fn members_keep_talking_while_host_is_away_and_host_sequences_once() {
    let (mut h, mut a, mut b) = (device("Meera"), device("Ada"), device("Ivy"));
    let room = room(&mut h, &mut [&mut a, &mut b]);
    assert_eq!(roster(&a, &room), roster(&b, &room));
    assert_eq!(roster(&a, &room).roster.members.len(), 3);
    // With the host answering, nobody connects directly.
    assert!(a.peer_plan().unwrap().is_empty());
    assert_eq!(summary(&mut a, &room)["direct"], false);

    host_away(&a, &room);
    host_away(&b, &room);
    assert_eq!(
        a.peer_plan().unwrap(),
        vec![(room.clone(), b.me.clone(), relay_order(None, 0))]
    );
    let shown = summary(&mut a, &room);
    assert_eq!(
        (shown["state"].clone(), shown["direct"].clone()),
        (json!("offline"), json!(true))
    );

    let sent = local(
        &mut a,
        json!({"op":"send","room":room,"text":"Build is green"}),
    );
    assert_eq!(sent["delivered"], false);
    let PeerResponse::Open { accepted, .. } = push(&mut a, &mut b, &room) else {
        panic!("peer refused direct delivery");
    };
    assert_eq!(
        accepted.as_ref(),
        sent["id"].as_str().map(str::to_owned).as_ref()
    );
    assert_eq!(count(&mut b, &room, "Build is green"), 1);
    // An acknowledged message is not offered to the same peer again.
    assert!(a.peer_request(&room, &b.me).unwrap().post.is_none());
    // Replaying the exact signed bytes earns an ACK without a second row.
    let replay = PeerRequest {
        room: room.clone(),
        roster: roster(&a, &room),
        post: Some(packet(&a, &sent["id"])),
    };
    assert!(matches!(
        b.peer_accept(&a.me, replay).unwrap(),
        PeerResponse::Open {
            accepted: Some(_),
            ..
        }
    ));
    assert_eq!(count(&mut b, &room, "Build is green"), 1);

    // The host returns: the queued message is sequenced once for everyone.
    exchange(&mut h, &mut a, &room);
    exchange(&mut h, &mut b, &room);
    assert_eq!(count(&mut h, &room, "Build is green"), 1);
    assert_eq!(count(&mut b, &room, "Build is green"), 1);
    let mine = local(&mut a, json!({"op":"tail","room":room}));
    assert_eq!(mine[0]["delivered"], true);
    assert!(a.peer_plan().unwrap().is_empty());
}

#[test]
fn removal_spreads_between_members_and_removed_member_is_refused() {
    let (mut h, mut a, mut b, mut c) =
        (device("Meera"), device("Ada"), device("Ivy"), device("Jo"));
    let room = room(&mut h, &mut [&mut a, &mut b, &mut c]);
    let before = roster(&a, &room).roster.revision;
    local(&mut h, json!({"op":"remove","room":room,"member":c.me}));
    // Only Ivy synced after the removal; then the host goes away.
    exchange(&mut h, &mut b, &room);
    assert_eq!(roster(&b, &room).roster.revision, before + 1);
    for s in [&a, &b, &c] {
        host_away(s, &room);
    }

    local(&mut c, json!({"op":"send","room":room,"text":"Still here"}));
    assert!(matches!(
        push(&mut c, &mut b, &room),
        PeerResponse::Closed { roster: None }
    ));
    assert_eq!(count(&mut b, &room, "Still here"), 0);
    // Ada has not seen the removal yet; this is the documented lease window.
    push(&mut c, &mut a, &room);
    assert_eq!(count(&mut a, &room, "Still here"), 1);

    // Ivy's newer host-signed roster reaches Ada directly.
    push(&mut b, &mut a, &room);
    assert_eq!(roster(&a, &room).roster.revision, before + 1);
    let names: Vec<_> = summary(&mut a, &room)["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].clone())
        .collect();
    assert_eq!(names, [json!("Meera"), json!("Ada"), json!("Ivy")]);
    local(
        &mut c,
        json!({"op":"send","room":room,"text":"After removal"}),
    );
    for _ in 0..2 {
        assert!(matches!(
            push(&mut c, &mut a, &room),
            PeerResponse::Closed { roster: None }
        ));
    }
    assert_eq!(count(&mut a, &room, "After removal"), 0);
    // Jo is never told who is still in the room.
    assert_eq!(roster(&c, &room).roster.revision, before);
}

#[test]
fn expired_lease_stops_direct_delivery() {
    let (mut h, mut a, mut b) = (device("Meera"), device("Ada"), device("Ivy"));
    let room = room(&mut h, &mut [&mut a, &mut b]);
    let current = roster(&a, &room).roster;
    let issued = db::now() - 2 * LEASE;
    let stale = Roster {
        revision: current.revision + 1,
        issued,
        expires: issued + LEASE,
        ..current
    }
    .sign(&h.key)
    .unwrap();
    for s in [&a, &b] {
        s.db.execute(
            "UPDATE rosters SET packet=? WHERE room=?",
            params![serde_json::to_string(&stale).unwrap(), room],
        )
        .unwrap();
        host_away(s, &room);
    }
    assert!(a.peer_plan().unwrap().is_empty());
    assert_eq!(summary(&mut a, &room)["direct"], false);
    assert!(a.peer_request(&room, &b.me).is_err());

    let sent = local(&mut a, json!({"op":"send","room":room,"text":"Too late"}));
    let req = PeerRequest {
        room: room.clone(),
        roster: stale,
        post: Some(packet(&a, &sent["id"])),
    };
    assert!(matches!(
        b.peer_accept(&a.me, req).unwrap(),
        PeerResponse::Closed { roster: Some(_) }
    ));
    assert_eq!(count(&mut b, &room, "Too late"), 0);
}

#[test]
fn forged_rosters_relayed_posts_and_misrouted_receipts_are_refused() {
    let (mut h, mut a, mut b, mut c) =
        (device("Meera"), device("Ada"), device("Ivy"), device("Jo"));
    let room = room(&mut h, &mut [&mut a, &mut b, &mut c]);
    for s in [&a, &b, &c] {
        host_away(s, &room);
    }

    // An outsider adds itself to a real roster; the host's signature fails.
    let x = device("Mallory");
    let mut forged = roster(&b, &room);
    forged.roster.revision += 1;
    forged.roster.members.push(Seat {
        id: x.me.clone(),
        name: x.name.clone(),
        relay: 0,
    });
    assert!(!forged.verify(&room, &h.me));
    let post = Message {
        room: room.clone(),
        id: hex(&[7; 16]),
        author: x.me.clone(),
        name: x.name.clone(),
        text: "Let me in".into(),
        at: db::now(),
        kind: "human".into(),
        target: None,
        reply_to: None,
        channel: None,
    }
    .sign(&x.key)
    .unwrap();
    let req = PeerRequest {
        room: room.clone(),
        roster: forged,
        post: Some(post),
    };
    assert!(matches!(
        b.peer_accept(&x.me, req).unwrap(),
        PeerResponse::Closed { roster: None }
    ));
    assert_eq!(count(&mut b, &room, "Let me in"), 0);
    assert_eq!(roster(&b, &room).roster.members.len(), 4);

    // A member cannot hand on someone else's message as its own delivery.
    let ivy = local(&mut b, json!({"op":"send","room":room,"text":"From Ivy"}));
    let relayed = PeerRequest {
        room: room.clone(),
        roster: roster(&a, &room),
        post: Some(packet(&b, &ivy["id"])),
    };
    assert!(matches!(
        c.peer_accept(&a.me, relayed).unwrap(),
        PeerResponse::Rejected { .. }
    ));
    assert_eq!(count(&mut c, &room, "From Ivy"), 0);

    // An ask reaches everyone; its private outcome only reaches the asker.
    let ask = local(
        &mut a,
        json!({"op":"send","room":room,"target":b.me,"text":"Is the API frozen?"}),
    );
    push(&mut a, &mut b, &room);
    push(&mut a, &mut c, &room);
    assert_eq!(count(&mut c, &room, "Is the API frozen?"), 1);
    let status = local(
        &mut b,
        json!({"op":"send","room":room,"kind":"ask_status","reply_to":ask["id"],"text":"declined"}),
    );
    // Ivy's own message goes to Jo first, the receipt is never offered to Jo.
    push(&mut b, &mut c, &room);
    assert!(b.peer_request(&room, &c.me).unwrap().post.is_none());
    let forced = PeerRequest {
        room: room.clone(),
        roster: roster(&b, &room),
        post: Some(packet(&b, &status["id"])),
    };
    assert!(matches!(
        c.peer_accept(&b.me, forced).unwrap(),
        PeerResponse::Rejected { .. }
    ));
    assert_eq!(count(&mut c, &room, "declined"), 0);
    push(&mut b, &mut a, &room);
    push(&mut b, &mut a, &room);
    assert_eq!(count(&mut a, &room, "declined"), 1);
}

#[test]
fn guests_get_no_roster_and_conflicting_rosters_fail_closed() {
    let (mut h, mut a) = (device("Meera"), device("Ada"));
    let room = room(&mut h, &mut [&mut a]);
    let link = local(&mut h, json!({"op":"invite","room":room}));
    let i = Invite::parse(link["link"].as_str().unwrap()).unwrap();
    let browser = device("Guest");
    let req = Request {
        presence: None,
        room: room.clone(),
        name: browser.name.clone(),
        guest: true,
        after: 0,
        nonce: Some(i.nonce),
        post: None,
        protocol: Some(PROTOCOL),
        app: Some(APP_VERSION.into()),
        relay: None,
        channels: None,
        board: None,
        boards: None,
        leave: false,
    };
    h.accept(&browser.me, req.clone()).unwrap();
    local(
        &mut h,
        json!({"op":"approve","room":room,"member":browser.me}),
    );
    let Response::Open { roster: none, .. } = h.accept(&browser.me, req).unwrap() else {
        panic!("guest not admitted");
    };
    assert!(none.is_none());
    // Guests are never listed as direct-delivery seats.
    exchange(&mut h, &mut a, &room);
    assert_eq!(roster(&a, &room).roster.members.len(), 2);

    // The same revision with a different member set is refused.
    let mut current = roster(&a, &room).roster;
    current.issued += 1;
    current.members[1].name = "Someone else".into();
    let conflicting = current.sign(&h.key).unwrap();
    assert!(State::install_roster(&a.db, &a.me, &room, &h.me, &conflicting).is_err());
}

#[test]
fn roster_lease_stops_at_the_room_end() {
    let (mut h, mut a) = (device("Meera"), device("Ada"));
    let room = room(&mut h, &mut [&mut a]);
    assert_eq!(
        roster(&a, &room).roster.expires,
        roster(&a, &room).roster.issued + LEASE
    );

    // The room now ends in ten minutes: the next roster stops there, and the
    // host does not keep handing out the cached hour-long one.
    let ends = now() + 600;
    h.db.execute("UPDATE rooms SET ends=? WHERE id=?", params![ends, room])
        .unwrap();
    exchange(&mut h, &mut a, &room);
    assert_eq!(roster(&h, &room).roster.expires, ends);
    assert_eq!(roster(&a, &room).roster.expires, ends);

    // Once the end has passed the host signs nothing new, and the room is
    // reported as ended.
    h.db.execute(
        "UPDATE rooms SET ends=? WHERE id=?",
        params![now() - 1, room],
    )
    .unwrap();
    assert_eq!(
        State::host_roster(&h.db, &h.key, &h.me, &room).unwrap(),
        None
    );
}

#[test]
fn no_direct_delivery_after_the_room_end() {
    let (mut h, mut a, mut b) = (device("Meera"), device("Ada"), device("Ivy"));
    let room = room(&mut h, &mut [&mut a, &mut b]);
    host_away(&a, &room);
    host_away(&b, &room);
    local(&mut a, json!({"op":"send","room":room,"text":"Last call"}));
    let req = a.peer_request(&room, &b.me).unwrap();

    // Both still hold a live hour-long roster, but by their own clocks the
    // room has ended and only the purge grace keeps it around.
    for s in [&a, &b] {
        s.db.execute(
            "UPDATE rooms SET ends=? WHERE id=?",
            params![now() - 1, room],
        )
        .unwrap();
        assert!(roster(s, &room).roster.live(now()));
    }
    assert!(a.peer_plan().unwrap().is_empty());
    assert!(a.peer_request(&room, &b.me).is_err());
    assert!(matches!(
        b.peer_accept(&a.me, req).unwrap(),
        PeerResponse::Closed { roster: None }
    ));
    assert_eq!(count(&mut b, &room, "Last call"), 0);
}

#[test]
fn members_reach_each_other_on_the_hosts_own_relays() {
    let (mut h, mut a, mut b) = (device("Meera"), device("Ada"), device("Ivy"));
    let own = [
        "https://relay.example.org/",
        "https://backup.example.net:8443/",
    ];
    for url in own {
        local(&mut h, json!({"op":"relays_set","add":url}));
    }
    let id = local(&mut h, json!({"op":"invite","name":"Own"}))["room"]
        .as_str()
        .unwrap()
        .to_owned();
    for m in [&mut a, &mut b] {
        admit(&mut h, m, &id);
    }
    for m in [&mut a, &mut b] {
        exchange(&mut h, m, &id);
    }
    host_away(&a, &id);
    let plan = a.peer_plan().unwrap();
    assert_eq!(plan.len(), 1);
    let (room, peer, relays) = &plan[0];
    assert_eq!((room, peer), (&id, &b.me));
    // Only the relays the host listed, from its home relay, never a built-in.
    assert_eq!(relays, &own.map(String::from).to_vec());
    assert!(relays.iter().all(|r| !RELAYS.contains(&r.as_str())));
}
