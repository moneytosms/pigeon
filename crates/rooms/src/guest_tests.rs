use super::*;

fn device(name: &str) -> State {
    State::initialize(rusqlite::Connection::open_in_memory().unwrap(), name).unwrap()
}

#[test]
fn approved_browser_can_ask_but_never_host_a_pigeon() {
    let (mut host, browser) = (device("Host"), device("Guest"));
    let invitation = host.local(&json!({"op":"invite"}), 0).unwrap();
    let i = Invite::parse(invitation["link"].as_str().unwrap()).unwrap();
    let mut req = Request {
        presence: None,
        room: i.room.clone(),
        name: browser.name.clone(),
        guest: true,
        after: 0,
        nonce: Some(i.nonce),
        post: None,
        protocol: Some(PROTOCOL),
        app: Some(APP_VERSION.into()),
        relay: None,
        leave: false,
        channels: Some(0),
        board: None,
        boards: None,
    };
    assert!(matches!(
        host.accept(&browser.me, req.clone()),
        Ok(Response::Pending)
    ));
    let pending = host
        .local(&json!({"op":"members","room":i.room}), 0)
        .unwrap();
    assert_eq!(pending["pending"][0]["guest"], true);
    host.local(
        &json!({"op":"approve","room":i.room,"member":browser.me}),
        0,
    )
    .unwrap();
    let mut fake = req.clone();
    fake.guest = false;
    assert!(matches!(
        host.accept(&browser.me, fake),
        Ok(Response::Declined)
    ));
    assert!(
        host.local(
            &json!({"op":"send","room":i.room,"text":"No guest agents","target":browser.me}),
            0
        )
        .is_err()
    );

    let msg = Message {
        room: i.room.clone(),
        id: "ba".repeat(16),
        author: browser.me.clone(),
        name: browser.name.clone(),
        text: "What changed?".into(),
        at: 123,
        kind: "human".into(),
        target: Some(host.me.clone()),
        reply_to: None,
        channel: None,
    };
    req.post = Some(msg.clone().sign(&browser.key).unwrap());
    let response = host.accept(&browser.me, req.clone()).unwrap();
    assert!(response.verify(&i.room, &host.me, &browser.me, 0));
    let Response::Open {
        members,
        events,
        accepted,
        ..
    } = response
    else {
        panic!("guest not admitted")
    };
    assert!(members.iter().any(|m| m.guest && m.id == browser.me));
    assert_eq!(accepted.as_ref(), Some(&msg.id));
    assert_eq!(events.len(), 1);
    for kind in ["pigeon", "ask_status"] {
        let forged = Message {
            id: "be".repeat(16),
            kind: kind.into(),
            target: None,
            reply_to: Some(msg.id.clone()),
            text: "declined".into(),
            ..msg.clone()
        };
        req.post = Some(forged.sign(&browser.key).unwrap());
        assert!(host.accept(&browser.me, req.clone()).is_err());
    }
    host.local(&json!({"op":"send","room":i.room,"kind":"pigeon","reply_to":msg.id,"text":"Added a test."}),0).unwrap();
    req.post = None;
    req.after = events[0].0;
    let Response::Open { events, .. } = host.accept(&browser.me, req.clone()).unwrap() else {
        panic!("no answer")
    };
    assert_eq!(events[0].1.message.kind, "pigeon");
    assert!(events[0].1.verify(&i.room));
    host.local(&json!({"op":"remove","room":i.room,"member":browser.me}), 0)
        .unwrap();
    assert!(matches!(
        host.accept(&browser.me, req),
        Ok(Response::Removed)
    ));
}

#[test]
fn rename_does_not_strand_a_delivery_or_duplicate_a_lost_receipt() {
    let (mut host, mut peer) = (device("Host"), device("Before"));
    let link = host.local(&json!({"op":"invite"}), 0).unwrap();
    let room = link["room"].as_str().unwrap();
    peer.local(&json!({"op":"join","link":link["link"]}), 0)
        .unwrap();
    host.accept(&peer.me, peer.sync_request(room).unwrap())
        .unwrap();
    host.local(&json!({"op":"approve","room":room,"member":peer.me}), 0)
        .unwrap();
    let request = peer.sync_request(room).unwrap();
    let response = host.accept(&peer.me, request.clone()).unwrap();
    peer.sync_apply(&host.me, &request, response).unwrap();
    peer.local(&json!({"op":"send","room":room,"text":"Retry me"}), 0)
        .unwrap();
    let _lost_ack = host
        .accept(&peer.me, peer.sync_request(room).unwrap())
        .unwrap();
    peer.local(&json!({"op":"rooms","local_name":"After"}), 0)
        .unwrap();
    for label in ["Before", "After"] {
        let req = peer.sync_request(room).unwrap();
        assert_eq!(req.name, label);
        let resp = host.accept(&peer.me, req.clone()).unwrap();
        peer.sync_apply(&host.me, &req, resp).unwrap();
    }
    let messages = host.local(&json!({"op":"tail","room":room}), 0).unwrap();
    assert_eq!(messages.as_array().unwrap().len(), 1);
    assert_eq!(messages[0]["name"], "Before");
    let members = host.local(&json!({"op":"members","room":room}), 0).unwrap();
    assert_eq!(members["members"][1]["name"], "After");
}
