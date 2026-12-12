//! Two disposable local identities. Not a daemon, wire invite protocol or live ACK.
#![forbid(unsafe_code)]
#![cfg(unix)]

use iroh::{Endpoint, EndpointAddr, RelayMode, TransportAddr, endpoint::presets};
use pigeon_admission::{Applicant, Guard, Invite};
use pigeon_core::{Event, Lease, Role, Room, SigningKey};
use pigeon_net::{ALPN, Link, MAX_FRAME, Roster};
use pigeon_store::{Receipt, Store};
use std::{
    io::{BufRead, Read},
    net::Ipv4Addr,
    path::Path,
    time::Duration,
};

const ROOM: [u8; 16] = [3; 16];
const CHANNEL: [u8; 16] = [4; 16];
const GUEST: [u8; 16] = [5; 16];
const MESSAGE: [u8; 16] = [6; 16];

async fn local() -> Endpoint {
    let endpoint = Endpoint::builder(presets::Minimal)
        .clear_address_lookup()
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await
        .unwrap();
    let sockets = endpoint.bound_sockets();
    assert_eq!(sockets.len(), 1);
    assert!(sockets[0].ip().is_loopback());
    endpoint
}

fn setup(path: &Path) -> Store {
    let mut store = Store::open(path).unwrap();
    store.create_room(ROOM, "Demo", 200, 1).unwrap();
    store.add_channel(ROOM, CHANNEL, "general", 1).unwrap();
    store
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "opens loopback sockets and disposable SQLite stores"]
async fn durable_delivery() {
    tokio::time::timeout(Duration::from_secs(15), demo(|_| true))
        .await
        .unwrap();
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "requires local approval on stdin"]
async fn manual_review() {
    demo(|applicant|{
        eprintln!("Local demo guest endpoint: {:02x?}\nType approve then Enter to grant the guest access. Anything else declines.",applicant.device);
        let mut answer = Vec::new();
        std::io::stdin().lock().take(9).read_until(b'\n', &mut answer).is_ok() && answer == b"approve\n"
    }).await;
}

async fn demo(consent: impl FnOnce(Applicant) -> bool) {
    let a = local().await;
    let b = local().await;
    let owner = SigningKey::from_bytes(&[1; 32]);
    let guest = SigningKey::from_bytes(&[2; 32]);
    let room = Room {
        room_id: ROOM,
        owner_id: [7; 16],
        owner_key: owner.verifying_key().to_bytes(),
        epoch: 1,
        expires_at: 200,
    };
    let mut guard = Guard::new(room, *a.id().as_bytes()).unwrap();

    // Invite and proof stay in this test harness. Both parties trust a
    // locally pinned owner key and use the actual negotiated endpoint IDs.
    let issued = guard.mint(&owner, 1, 80).unwrap();
    let invite = Invite::decode(&issued.expose()).unwrap();
    assert_eq!(
        invite.preview(room.owner_key, 2).unwrap(),
        (ROOM, *a.id().as_bytes())
    );
    let address = EndpointAddr::from_parts(a.id(), [TransportAddr::Ip(a.bound_sockets()[0])]);
    let connect = || async {
        let (tx, rx) = tokio::join!(b.connect(address.clone(), ALPN), async {
            a.accept().await.unwrap().await.unwrap()
        });
        let tx = tx.unwrap();
        assert_eq!(tx.remote_id(), a.id());
        assert_eq!(rx.remote_id(), b.id());
        (tx, rx)
    };
    let (tx, rx) = tokio::time::timeout(Duration::from_secs(5), connect())
        .await
        .unwrap();
    let signing = guest.verifying_key().to_bytes();
    let proof = invite.proof(GUEST, *b.id().as_bytes(), &guest);
    let remote = *rx.remote_id().as_bytes();
    let review = guard
        .review(&invite, remote, GUEST, signing, proof, 2)
        .unwrap();
    assert_eq!(
        review.applicant(),
        Applicant {
            member: GUEST,
            device: remote,
            signing
        }
    );
    let receiver = Link {
        local: *a.id().as_bytes(),
        remote,
        room_id: ROOM,
        channel_id: CHANNEL,
    };
    assert!(receiver.admit(2, |_| None).is_err());
    // Never persist or disclose any room data at the review stage.
    tx.close(0u32.into(), b"review");
    let _ = tokio::time::timeout(Duration::from_secs(3), rx.closed())
        .await
        .unwrap();
    if !consent(review.applicant()) {
        tokio::join!(a.close(), b.close());
        eprintln!("Declined. No lease issued or message queued.");
        return;
    }
    let member = guard.approve(review, &owner, 3).unwrap();
    assert!(
        guard
            .review(&invite, remote, GUEST, signing, proof, 3)
            .is_err()
    );
    let host = room
        .issue(
            Lease {
                room_id: ROOM,
                author_id: room.owner_id,
                device: receiver.local,
                signing_key: room.owner_key,
                role: Role::Owner,
                epoch: 1,
                issued_at: 1,
                expires_at: 200,
            },
            &owner,
            3,
        )
        .unwrap();
    let event = room
        .seal(
            &member,
            &guest,
            Event {
                room_id: ROOM,
                channel_id: CHANNEL,
                author_id: GUEST,
                device: *b.id().as_bytes(),
                event_id: MESSAGE,
                author_seq: 1,
                lamport: 1,
                created_at: 4,
                epoch: 1,
                reply_to: None,
                body: "Hello after reconnect".into(),
            },
            4,
        )
        .unwrap();
    let sender_dir = tempfile::tempdir().unwrap();
    let receiver_dir = tempfile::tempdir().unwrap();
    let out = sender_dir.path().join("db");
    let inbox = receiver_dir.path().join("db");
    assert_eq!(
        setup(&out).enqueue(&event, &[room.owner_id], 4),
        Ok(Receipt::Inserted)
    );
    drop(setup(&inbox));

    // First attempt commits but loses the acknowledgement. No connection
    // or SQLite handle is reused between the two transmissions.
    for (now, expected) in [(5, Receipt::Inserted), (6, Receipt::Duplicate)] {
        let (tx, rx) = tokio::time::timeout(Duration::from_secs(5), connect())
            .await
            .unwrap();
        let send = Link {
            local: *b.id().as_bytes(),
            remote: *tx.remote_id().as_bytes(),
            ..receiver
        };
        let recv = Link {
            remote: *rx.remote_id().as_bytes(),
            ..receiver
        };
        let ab = |_: &Link| {
            Some(Roster {
                room: &room,
                local_lease: &member,
                remote_lease: &host,
            })
        };
        let ba = |_: &Link| {
            Some(Roster {
                room: &room,
                local_lease: &host,
                remote_lease: &member,
            })
        };
        send.admit(now, ab).unwrap();
        recv.admit(now, ba).unwrap();
        let queued = Store::open(&out)
            .unwrap()
            .pending(ROOM, room.owner_id, 2, now)
            .unwrap();
        assert_eq!(queued.len(), 1);
        let signed = send.outbound(&queued[0].wire, now, ab).unwrap();
        let bytes = tokio::time::timeout(Duration::from_secs(3), async {
            let mut s = tx.open_uni().await.unwrap();
            s.write_all(&signed.encode()).await.unwrap();
            s.finish().unwrap();
            rx.accept_uni()
                .await
                .unwrap()
                .read_to_end(MAX_FRAME)
                .await
                .unwrap()
        })
        .await
        .unwrap();
        let verified = recv.receive(&bytes, now, ba).unwrap();
        assert_eq!(
            Store::open(&inbox).unwrap().persist(&verified, now),
            Ok(expected)
        );
        tx.close(0u32.into(), b"disconnect");
        let _ = tokio::time::timeout(Duration::from_secs(3), rx.closed())
            .await
            .unwrap();
        let history = Store::open(&inbox)
            .unwrap()
            .recent(ROOM, CHANNEL, 2, now)
            .unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].event_id, MESSAGE);
        assert_eq!(history[0].body, event.event().body);
    }
    // A local assertion substitutes for a future authenticated ACK frame.
    assert!(
        Store::open(&out)
            .unwrap()
            .acknowledge(ROOM, room.owner_id, MESSAGE, 7)
            .unwrap()
    );
    assert!(
        Store::open(&out)
            .unwrap()
            .pending(ROOM, room.owner_id, 1, 7)
            .unwrap()
            .is_empty()
    );
    tokio::join!(a.close(), b.close());
    eprintln!("Approved, delivered twice, persisted once. Sender queue cleared locally.");
}
