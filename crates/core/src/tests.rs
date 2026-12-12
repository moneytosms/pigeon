use super::*;

fn identity(n: u8) -> SigningKey {
    SigningKey::from_bytes(&[n; 32])
}

fn fixture() -> (Room, Lease, Event) {
    let room = Room {
        room_id: [1; 16],
        owner_id: [2; 16],
        owner_key: identity(1).verifying_key().to_bytes(),
        epoch: 3,
        expires_at: 5000,
    };
    let lease = Lease {
        room_id: room.room_id,
        author_id: [3; 16],
        device: identity(2).verifying_key().to_bytes(),
        signing_key: identity(3).verifying_key().to_bytes(),
        role: Role::Member,
        epoch: room.epoch,
        issued_at: 100,
        expires_at: 3700,
    };
    let event = Event {
        room_id: lease.room_id,
        channel_id: [4; 16],
        author_id: lease.author_id,
        device: lease.device,
        event_id: [5; 16],
        author_seq: 1,
        lamport: 2,
        created_at: 110,
        epoch: lease.epoch,
        reply_to: None,
        body: "@name /run <script> 🐦".to_owned(),
    };
    (room, lease, event)
}

fn frame(room: Room, lease: Lease, event: Event) -> Vec<u8> {
    let cert = room.issue(lease, &identity(1), 100).unwrap();
    room.seal(&cert, &identity(3), event, 110).unwrap().encode()
}

#[test]
fn inert_text_and_maximum_frame_round_trip() {
    let (room, l, mut e) = fixture();
    for full in [false, true] {
        if full {
            e.body = "é".repeat(MAX_TEXT / 2);
            e.reply_to = Some([6; 16]);
        }
        let b = frame(room, l, e.clone());
        if full {
            assert_eq!(b.len(), MAX_FRAME);
        }
        let got = room.open(&b, l.device, e.channel_id, 110).unwrap();
        assert!(got.event() == &e);
        assert_eq!(got.lease(), &l);
        assert_eq!(got.encode(), b);
        assert_eq!(frame(room, l, e.clone()), b);
    }
}

#[test]
fn expired_stale_or_foreign_frames_never_admitted() {
    let (room, l, e) = fixture();
    let b = frame(room, l, e.clone());
    for t in [99, 109, 3700, 5000] {
        assert!(room.open(&b, l.device, e.channel_id, t).is_err());
    }
    for r in [
        Room { epoch: 4, ..room },
        Room {
            room_id: [7; 16],
            ..room
        },
        Room {
            expires_at: 110,
            ..room
        },
        Room {
            owner_key: identity(4).verifying_key().to_bytes(),
            ..room
        },
    ] {
        assert!(r.open(&b, l.device, e.channel_id, 110).is_err());
    }
    assert!(room.open(&b, room.owner_key, e.channel_id, 110).is_err());
    assert!(room.open(&b, l.device, [7; 16], 110).is_err());
}

#[test]
fn reject_bad_lease_and_impersonation() {
    let (room, l, e) = fixture();
    for bad in [
        Lease {
            role: Role::Owner,
            ..l
        },
        Lease {
            author_id: room.owner_id,
            ..l
        },
        Lease {
            signing_key: room.owner_key,
            ..l
        },
        Lease {
            device: [0; 32],
            ..l
        },
        Lease {
            expires_at: 3701,
            ..l
        },
        Lease {
            expires_at: 99,
            ..l
        },
        Lease {
            issued_at: 101,
            ..l
        },
        Lease { epoch: 0, ..l },
    ] {
        assert!(room.issue(bad, &identity(1), 100).is_err());
    }
    assert!(room.issue(l, &identity(2), 100).is_err());
    let cert = room.issue(l, &identity(1), 100).unwrap();
    assert!(room.seal(&cert, &identity(2), e.clone(), 110).is_err());
    assert!(room
        .seal(
            &cert,
            &identity(3),
            Event {
                author_id: room.owner_id,
                ..e
            },
            110
        )
        .is_err());
}

#[test]
fn version_signature_and_bounds() {
    let (room, l, e) = fixture();
    let b = frame(room, l, e.clone());
    let read = |bytes: &[u8]| room.open(bytes, l.device, e.channel_id, 110);
    for i in [0, 8, 9, 17, 9 + LEASE_LEN - 1, b.len() - 65, b.len() - 1] {
        let mut corrupt = b.clone();
        corrupt[i] ^= 1;
        assert!(read(&corrupt).is_err());
    }
    for n in [0, 7, 8, 9, LEASE_LEN, b.len() - 1] {
        assert!(read(&b[..n]).is_err());
    }
    assert!(read(&vec![0; MAX_FRAME + 1]).is_err());
    // A valid member signature cannot authorize another origin, kind,
    // non-canonical optional ID, malformed UTF-8, or trailing bytes.
    let pos = 9 + LEASE_LEN;
    for i in [pos, pos + 1, pos + 2 + 32 + 24, b.len() - 65] {
        let mut modified = b[..b.len() - 64].to_vec();
        modified[i] = 255;
        assert!(read(&sign(modified, &identity(3))).is_err());
    }
    let mut extra = b[..b.len() - 64].to_vec();
    extra.push(0);
    assert!(read(&sign(extra, &identity(3))).is_err());
}

#[test]
fn reject_invalid_payload_and_clock_values() {
    let (room, l, e) = fixture();
    let cert = room.issue(l, &identity(1), 100).unwrap();
    for bad in [
        Event {
            author_seq: 0,
            ..e.clone()
        },
        Event {
            lamport: u64::MAX,
            ..e.clone()
        },
        Event {
            reply_to: Some(e.event_id),
            ..e.clone()
        },
        Event {
            body: "  ".into(),
            ..e.clone()
        },
        Event {
            body: "é".repeat(MAX_TEXT / 2 + 1),
            ..e.clone()
        },
        Event {
            created_at: 99,
            ..e.clone()
        },
        Event {
            body: "x\0y".into(),
            ..e.clone()
        },
    ] {
        assert!(room.seal(&cert, &identity(3), bad, 110).is_err());
    }
}

#[test]
fn total_order_does_not_depend_on_wall_time() {
    let (_, _, e) = fixture();
    let mut later = e.clone();
    later.created_at -= 1;
    later.event_id = [6; 16];
    assert!(e.order_key() < later.order_key());
    later.event_id = [1; 16];
    later.author_id = [9; 16];
    assert!(e.order_key() < later.order_key());
    later.lamport = 1;
    assert!(later.order_key() < e.order_key());
}
