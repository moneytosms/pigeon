use pigeon_core::{Event, Lease, Role, Room, SigningKey};
use pigeon_net::{Link, Roster, MAX_FRAME};

#[test]
fn reauthorize_each_direction_against_live_state() {
    let owner = SigningKey::from_bytes(&[1; 32]);
    let guest = SigningKey::from_bytes(&[2; 32]);
    let room = Room {
        room_id: [3; 16],
        owner_id: [4; 16],
        owner_key: owner.verifying_key().to_bytes(),
        epoch: 1,
        expires_at: 200,
    };
    let sender = Link {
        local: SigningKey::from_bytes(&[8; 32]).verifying_key().to_bytes(),
        remote: SigningKey::from_bytes(&[9; 32]).verifying_key().to_bytes(),
        room_id: room.room_id,
        channel_id: [5; 16],
    };
    let receiver = Link {
        local: sender.remote,
        remote: sender.local,
        ..sender
    };
    let host = Lease {
        room_id: room.room_id,
        author_id: room.owner_id,
        device: sender.local,
        signing_key: room.owner_key,
        role: Role::Owner,
        epoch: 1,
        issued_at: 1,
        expires_at: 100,
    };
    let member = Lease {
        author_id: [6; 16],
        device: receiver.local,
        signing_key: guest.verifying_key().to_bytes(),
        role: Role::Member,
        ..host
    };
    let first = room.issue(host, &owner, 1).unwrap();
    let second = room.issue(member, &owner, 1).unwrap();
    let ab = |_: &Link| {
        Some(Roster {
            room: &room,
            local_lease: &first,
            remote_lease: &second,
        })
    };
    let ba = |_: &Link| {
        Some(Roster {
            room: &room,
            local_lease: &second,
            remote_lease: &first,
        })
    };
    sender.admit(2, ab).unwrap();
    receiver.admit(2, ba).unwrap();
    let event = Event {
        room_id: room.room_id,
        channel_id: sender.channel_id,
        author_id: room.owner_id,
        device: sender.local,
        event_id: [7; 16],
        author_seq: 1,
        lamport: 1,
        created_at: 2,
        epoch: 1,
        reply_to: None,
        body: "synthetic".into(),
    };
    let frame = room.seal(&first, &owner, event, 2).unwrap().encode();
    let outgoing = sender.outbound(&frame, 2, ab).unwrap();

    // Share ingress across sessions. A permit closes on drop, but reconnecting
    // does not grant an independent burst or a reusable admission snapshot.
    let gate = pigeon_net::ingress::Ingress::default();
    let begin = || {
        gate.begin(receiver.remote)
            .unwrap()
            .admit(&receiver, 2, ba)
            .unwrap()
    };
    let first_read = begin();
    let second_read = begin();
    assert!(gate.clone().begin(receiver.remote).is_err());
    assert!(gate.begin(sender.remote).is_ok());
    drop(second_read);
    let read = begin();
    assert_eq!(first_read.receive(&frame, 3, ba).unwrap().encode(), frame);
    assert!(read.receive(&frame, 3, |_| None).is_err());
    assert!(begin().receive(&frame, 100, ba).is_err());
    assert!(begin().accept_with(&[], |_| panic!()).is_err());
    assert!(begin()
        .accept_with(&vec![0; MAX_FRAME + 1], |_| panic!())
        .is_err());
    let result = begin().accept_with(&frame, |link| link.receive(&frame, 3, ba));
    assert_eq!(result.unwrap().unwrap().encode(), frame);

    assert_eq!(outgoing.encode(), frame);
    assert_eq!(
        receiver.receive(&frame, 3, ba).unwrap().event().body,
        "synthetic"
    );
    assert!(sender.receive(&frame, 3, ab).is_err());
    assert!(receiver.outbound(&frame, 3, ba).is_err());
    assert!(receiver.receive(&frame, 3, |_| None).is_err());
    assert!(sender.outbound(&frame, 3, |_| None).is_err());
    assert!(receiver.admit(100, ba).is_err());
    assert!(sender.outbound(&frame, 100, ab).is_err());
    assert!(receiver.receive(&frame, 100, ba).is_err());
    assert!(receiver.admit(2, ab).is_err());
    assert!(Link {
        room_id: [42; 16],
        ..receiver
    }
    .admit(2, ba)
    .is_err());
    assert!(Link {
        channel_id: [42; 16],
        ..receiver
    }
    .receive(&frame, 2, ba)
    .is_err());
    assert!(Link {
        remote: receiver.local,
        ..receiver
    }
    .admit(2, ba)
    .is_err());
    let rotated = Room { epoch: 2, ..room };
    assert!(receiver
        .receive(&frame, 3, |_| Some(Roster {
            room: &rotated,
            local_lease: &second,
            remote_lease: &first
        }))
        .is_err());
    let replacement = room
        .issue(
            Lease {
                issued_at: 3,
                ..host
            },
            &owner,
            3,
        )
        .unwrap();
    assert!(receiver
        .receive(&frame, 3, |_| Some(Roster {
            room: &room,
            local_lease: &second,
            remote_lease: &replacement
        }))
        .is_err());
}

#[test]
fn reject_invalid_sizes_before_roster_lookup() {
    let link = Link {
        local: [1; 32],
        remote: [2; 32],
        room_id: [1; 16],
        channel_id: [2; 16],
    };
    for bytes in [vec![], vec![0; MAX_FRAME + 1]] {
        assert!(link.receive(&bytes, 1, |_| panic!()).is_err());
        assert!(link.outbound(&bytes, 1, |_| panic!()).is_err());
    }
}
