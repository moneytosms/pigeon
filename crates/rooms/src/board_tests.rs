//! Team boards (#78) over the room sync: signed posts from native members on
//! protocol 3 or later, newest per member, never in the chat history.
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
fn post(s: &mut State, room: &str, text: &str) {
    local(s, json!({"op":"board_post","room":room,"text":text}));
}
fn boards(s: &mut State, room: &str) -> Vec<(String, String)> {
    local(s, json!({"op":"boards","room":room}))
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["name"].as_str().unwrap().to_owned(),
                b["text"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}
fn pending(s: &State, room: &str) -> bool {
    s.db.query_row(
        "SELECT EXISTS(SELECT 1 FROM board_out WHERE room=?)",
        [room],
        |r| r.get(0),
    )
    .unwrap()
}
fn room_of(h: &mut State) -> String {
    local(h, json!({"op":"invite","name":"Sprint"}))["room"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn boards_reach_members_newest_first_and_stay_out_of_chat() {
    let (mut h, mut a, mut b) = (peer("Meera"), peer("Ada"), peer("Ivy"));
    let room = room_of(&mut h);
    invite(&mut h, &mut a, &room);
    invite(&mut h, &mut b, &room);

    post(&mut a, &room, "ada board 1");
    assert!(pending(&a, &room));
    exchange(&mut h, &mut a, &room);
    // The host echoed it back, so it is no longer pending.
    assert!(!pending(&a, &room));
    post(&mut h, &room, "meera board");
    exchange(&mut h, &mut b, &room);
    let seen = boards(&mut b, &room);
    assert_eq!(
        seen,
        vec![
            ("Ada".into(), "ada board 1".into()),
            ("Meera".into(), "meera board".into())
        ]
    );
    // Board posts are not chat.
    for s in [&mut h, &mut a, &mut b] {
        assert!(
            !local(s, json!({"op":"tail","room":room}))
                .to_string()
                .contains("board")
        );
    }

    // A newer post replaces the older one; each member appears once.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    post(&mut a, &room, "ada board 2");
    exchange(&mut h, &mut a, &room);
    exchange(&mut h, &mut b, &room);
    assert_eq!(
        boards(&mut b, &room),
        vec![
            ("Meera".into(), "meera board".into()),
            ("Ada".into(), "ada board 2".into())
        ]
    );
    // Nobody sees their own board in the team view.
    exchange(&mut h, &mut a, &room);
    assert_eq!(
        boards(&mut a, &room),
        vec![("Meera".into(), "meera board".into())]
    );

    // A removed member's board goes with them.
    local(&mut h, json!({"op":"remove","room":room,"member":a.me}));
    exchange(&mut h, &mut b, &room);
    assert_eq!(
        boards(&mut b, &room),
        vec![("Meera".into(), "meera board".into())]
    );
    exchange(&mut h, &mut a, &room);
    assert!(boards(&mut a, &room).is_empty());
}

#[test]
fn older_peers_and_forged_posts_get_no_boards() {
    let (mut h, mut a, mut b) = (peer("Meera"), peer("Ada"), peer("Ivy"));
    let room = room_of(&mut h);
    invite(&mut h, &mut a, &room);
    invite(&mut h, &mut b, &room);
    post(&mut h, &room, "meera board");

    // A peer that announces protocol 2 neither sends nor receives boards.
    post(&mut a, &room, "ada board");
    let mut old = a.sync_request(&room).unwrap();
    assert!(old.board.is_some() && old.boards.is_some());
    old.protocol = Some(2);
    let Response::Open { boards, .. } = h.accept(&a.me, old).unwrap() else {
        panic!("open");
    };
    assert!(boards.is_empty());
    assert_eq!(
        boards_held(&h, &room),
        1,
        "only the host's own board is stored"
    );

    // A member whose host announced protocol 2 sends neither field.
    a.db.execute("UPDATE rooms SET host_protocol=2 WHERE id=?", params![room])
        .unwrap();
    let req = a.sync_request(&room).unwrap();
    assert!(req.board.is_none() && req.boards.is_none());
    let wire = serde_json::to_string(&req).unwrap();
    assert!(!wire.contains("board"));

    // One member cannot post as another.
    post(&mut b, &room, "ivy board");
    let theirs = b.sync_request(&room).unwrap().board.unwrap();
    a.db.execute("UPDATE rooms SET host_protocol=3 WHERE id=?", params![room])
        .unwrap();
    let mut forged = a.sync_request(&room).unwrap();
    forged.board = Some(theirs.clone());
    h.accept(&a.me, forged).unwrap();
    assert_eq!(boards_held(&h, &room), 1);
    // An altered post is ignored too.
    let mut altered = b.sync_request(&room).unwrap();
    altered.board.as_mut().unwrap().board.text = "changed".into();
    h.accept(&b.me, altered).unwrap();
    assert_eq!(boards_held(&h, &room), 1);
    // The real one is kept.
    exchange(&mut h, &mut b, &room);
    assert_eq!(boards_held(&h, &room), 2);
    assert!(!pending(&b, &room));
}

#[test]
fn a_chat_post_goes_first_and_ending_the_room_drops_boards() {
    let (mut h, mut a) = (peer("Meera"), peer("Ada"));
    let room = room_of(&mut h);
    invite(&mut h, &mut a, &room);
    post(&mut a, &room, "ada board");
    local(&mut a, json!({"op":"send","room":room,"text":"hello"}));
    let req = a.sync_request(&room).unwrap();
    assert!(req.post.is_some() && req.board.is_none());
    exchange(&mut h, &mut a, &room);
    assert!(pending(&a, &room));
    exchange(&mut h, &mut a, &room);
    assert!(!pending(&a, &room));
    assert_eq!(boards_held(&h, &room), 1);

    local(&mut h, json!({"op":"room_end","room":room}));
    assert_eq!(boards_held(&h, &room), 0);
    assert!(
        a.local(&json!({"op":"board_post","room":room,"text":"late"}), 0)
            .is_ok()
    );
    exchange(&mut h, &mut a, &room);
    assert_eq!(boards_held(&a, &room), 0);
    assert!(!pending(&a, &room));
}

fn boards_held(s: &State, room: &str) -> u64 {
    s.db.query_row("SELECT COUNT(*) FROM boards WHERE room=?", [room], |r| {
        r.get(0)
    })
    .unwrap()
}
