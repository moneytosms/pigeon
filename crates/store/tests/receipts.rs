//! Exercise only public APIs and durable stores; no simulated ACK callbacks.
#![cfg(unix)]

use ed25519_dalek::Signer;
use pigeon_core::{Event, Id, Room, SigningKey, VerifiedEvent};
use pigeon_net::{Link, ACK_LEN};
use pigeon_store::{Member, Receipt, Roster, Store};

const ROOM: Id = [1; 16];
const CHANNEL: Id = [2; 16];
const OWNER: Id = [3; 16];
const PEER: Id = [4; 16];
const OTHER: Id = [5; 16];

fn key(n: u8) -> SigningKey {
    SigningKey::from_bytes(&[n; 32])
}

fn peer(id: Id) -> Member {
    Member {
        member: id,
        device: key(id[0] + 10).verifying_key().to_bytes(),
        signing: key(id[0]).verifying_key().to_bytes(),
    }
}

fn roster() -> Roster {
    let host = key(OWNER[0]);
    let room = Room {
        room_id: ROOM,
        owner_id: OWNER,
        owner_key: peer(OWNER).signing,
        epoch: 1,
        expires_at: 8000,
    };
    Roster::new(room, peer(OWNER).device, &host, 1)
        .unwrap()
        .admit(peer(PEER), &host, 2)
        .unwrap()
        .admit(peer(OTHER), &host, 3)
        .unwrap()
}

fn link(local: Id, remote: Id) -> Link {
    Link {
        local: peer(local).device,
        remote: peer(remote).device,
        room_id: ROOM,
        channel_id: CHANNEL,
    }
}

fn message(r: &Roster, n: u8, body: &str, when: u64) -> VerifiedEvent {
    r.room()
        .seal(
            r.lease(OWNER).unwrap(),
            &key(OWNER[0]),
            Event {
                room_id: ROOM,
                channel_id: CHANNEL,
                author_id: OWNER,
                device: peer(OWNER).device,
                event_id: [n; 16],
                author_seq: n.into(),
                lamport: n.into(),
                created_at: when,
                epoch: r.room().epoch,
                reply_to: None,
                body: body.to_owned(),
            },
            when,
        )
        .unwrap()
}

fn setup(r: &Roster) -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Store::open(&dir.path().join("db")).unwrap();
    s.create_room(ROOM, "Synthetic", r.room().expires_at, 1)
        .unwrap();
    s.add_channel(ROOM, CHANNEL, "general", 1).unwrap();
    s.install_roster(r, 3).unwrap();
    (dir, s)
}

#[test]
fn lost_receipt_reconnect_and_duplicate_do_not_change_the_audience() {
    let r = roster();
    let (a, mut tx) = setup(&r);
    let (b, mut rx) = setup(&r);
    let event = message(&r, 6, "hello", 4);
    let forward = link(OWNER, PEER);
    let reverse = link(PEER, OWNER);
    tx.enqueue(&event, &[PEER, OTHER], 4).unwrap();
    let wire = tx.pending(ROOM, PEER, 1, 4).unwrap().remove(0).wire;
    let signer = key(PEER[0]);
    let (first, lost) = rx.receive_and_ack(&reverse, &wire, &signer, 5).unwrap();
    assert_eq!(first, Receipt::Inserted);
    drop((tx, rx));
    let mut tx = Store::open(&a.path().join("db")).unwrap();
    let mut rx = Store::open(&b.path().join("db")).unwrap();
    assert_eq!(tx.pending(ROOM, PEER, 2, 6).unwrap().len(), 1);
    let (again, ack) = rx.receive_and_ack(&reverse, &wire, &signer, 6).unwrap();
    assert_eq!(again, Receipt::Duplicate);
    assert_eq!(rx.recent(ROOM, CHANNEL, 10, 6).unwrap().len(), 1);
    assert_eq!(ack.len(), ACK_LEN);
    assert_eq!(lost, ack);
    assert!(tx.apply_ack(&forward, &wire, &ack, 7).unwrap());
    drop(tx);
    let mut tx = Store::open(&a.path().join("db")).unwrap();
    assert!(!tx.apply_ack(&forward, &wire, &lost, 8).unwrap());
    assert_eq!(tx.enqueue(&event, &[PEER], 8).unwrap(), Receipt::Duplicate);
    assert!(tx.pending(ROOM, PEER, 1, 8).unwrap().is_empty());
    assert_eq!(tx.pending(ROOM, OTHER, 2, 8).unwrap().len(), 1);
}

#[test]
fn invalid_frames_wrong_peer_and_another_message_cannot_settle_delivery() {
    let r = roster();
    let (_a, mut tx) = setup(&r);
    let (_b, mut rx) = setup(&r);
    let event = message(&r, 6, "first", 4);
    let second = message(&r, 7, "second", 4);
    let forward = link(OWNER, PEER);
    tx.enqueue(&event, &[PEER, OTHER], 4).unwrap();
    tx.enqueue(&second, &[PEER], 4).unwrap();
    let wire = event.encode();
    let (_, ack) = rx
        .receive_and_ack(&link(PEER, OWNER), &wire, &key(PEER[0]), 5)
        .unwrap();
    let mut extra = ack.clone();
    extra.push(0);
    for bad in [&[][..], &ack[..ACK_LEN - 1], &extra, &wire] {
        assert!(tx.apply_ack(&forward, &wire, bad, 6).is_err());
    }
    // Change a domain byte and re-sign it with the correct key. A valid
    // signature without the exact protocol context is insufficient.
    let mut domain = ack[..ACK_LEN - 64].to_vec();
    domain[0] ^= 1;
    domain.extend(key(PEER[0]).sign(&domain).to_bytes());
    assert!(tx.apply_ack(&forward, &wire, &domain, 6).is_err());
    let mut wrong_signer = ack[..ACK_LEN - 64].to_vec();
    wrong_signer.extend(key(OTHER[0]).sign(&wrong_signer).to_bytes());
    assert!(tx.apply_ack(&forward, &wire, &wrong_signer, 6).is_err());
    assert!(tx.apply_ack(&forward, &second.encode(), &ack, 6).is_err());
    for wrong in [
        link(OWNER, OTHER),
        link(PEER, OWNER),
        Link {
            channel_id: [42; 16],
            ..forward
        },
        Link {
            room_id: [42; 16],
            ..forward
        },
    ] {
        assert!(tx.apply_ack(&wrong, &wire, &ack, 6).is_err());
    }
    assert_eq!(tx.pending(ROOM, PEER, 3, 6).unwrap().len(), 2);
    assert_eq!(tx.pending(ROOM, OTHER, 3, 6).unwrap().len(), 1);
}

#[test]
fn a_valid_receipt_for_colliding_signed_bytes_is_not_a_receipt_for_the_queue() {
    let r = roster();
    let (_a, mut tx) = setup(&r);
    let (_b, mut rx) = setup(&r);
    let first = message(&r, 6, "one", 4);
    let collision = message(&r, 6, "two", 4).encode();
    tx.enqueue(&first, &[PEER], 4).unwrap();
    let reverse = link(PEER, OWNER);
    let forward = link(OWNER, PEER);
    let signer = key(PEER[0]);
    let (_, ack) = rx
        .receive_and_ack(&reverse, &collision, &signer, 5)
        .unwrap();
    assert!(rx
        .receive_and_ack(&reverse, &first.encode(), &signer, 6)
        .is_err());
    assert!(tx.apply_ack(&forward, &first.encode(), &ack, 6).is_err());
    assert!(!tx.apply_ack(&forward, &collision, &ack, 6).unwrap());
    assert_eq!(
        tx.pending(ROOM, PEER, 2, 6).unwrap()[0].wire,
        first.encode()
    );
}

#[test]
fn no_ack_for_wrong_key_missing_roster_expiry_rollback_or_revocation() {
    let r = roster();
    let (_a, mut tx) = setup(&r);
    let (_b, mut rx) = setup(&r);
    let dir = tempfile::tempdir().unwrap();
    let mut local = Store::open(&dir.path().join("db")).unwrap();
    local.create_room(ROOM, "No roster", 8000, 1).unwrap();
    local.add_channel(ROOM, CHANNEL, "general", 1).unwrap();
    let event = message(&r, 6, "only after admission", 4);
    let wire = event.encode();
    let reverse = link(PEER, OWNER);
    let forward = link(OWNER, PEER);
    let signer = key(PEER[0]);
    assert!(local.receive_and_ack(&reverse, &wire, &signer, 5).is_err());
    assert!(rx
        .receive_and_ack(&reverse, &wire, &key(OTHER[0]), 5)
        .is_err());
    let history = message(&r, 7, "before admission", 1).encode();
    assert!(rx.receive_and_ack(&reverse, &history, &signer, 5).is_err());
    assert!(rx.recent(ROOM, CHANNEL, 1, 5).unwrap().is_empty());
    tx.enqueue(&event, &[PEER], 5).unwrap();
    let (_, ack) = rx.receive_and_ack(&reverse, &wire, &signer, 5).unwrap();
    assert!(tx.apply_ack(&forward, &wire, &ack, 4).is_err());
    assert!(tx
        .apply_ack(&forward, &wire, &ack, r.valid_until())
        .is_err());
    assert!(tx
        .apply_ack(&forward, &wire, &ack, r.room().expires_at)
        .is_err());
    let revoked = r.revoke(PEER, &key(OWNER[0]), 6).unwrap();
    tx.install_roster(&revoked, 6).unwrap();
    rx.install_roster(&revoked, 6).unwrap();
    assert!(rx.receive_and_ack(&reverse, &wire, &signer, 7).is_err());
    assert!(tx.apply_ack(&forward, &wire, &ack, 7).is_err());
}

#[test]
fn commit_failure_returns_no_receipt_and_allows_clean_retry() {
    // This fixture defers a foreign-key check until COMMIT, after message,
    // FTS index and room counters have all been written.
    let r = roster();
    let (dir, mut receiver) = setup(&r);
    let db = rusqlite::Connection::open(dir.path().join("db/pigeon.sqlite")).unwrap();
    db.execute_batch(
        "CREATE TABLE check_at_commit (
             missing BLOB REFERENCES rooms(room) DEFERRABLE INITIALLY DEFERRED
         );
         CREATE TRIGGER reject_commit AFTER INSERT ON messages BEGIN
             INSERT INTO check_at_commit VALUES (zeroblob(16));
         END;",
    )
    .unwrap();
    let wire = message(&r, 6, "commit failure", 4).encode();
    let signer = key(PEER[0]);
    let route = link(PEER, OWNER);
    assert_eq!(
        receiver.receive_and_ack(&route, &wire, &signer, 5),
        Err(pigeon_store::Error::Database)
    );
    let observer = Store::open(&dir.path().join("db")).unwrap();
    assert!(observer.recent(ROOM, CHANNEL, 1, 5).unwrap().is_empty());
    assert!(observer
        .search(ROOM, CHANNEL, "failure", 1, 5)
        .unwrap()
        .is_empty());
    db.execute_batch("DROP TRIGGER reject_commit; DROP TABLE check_at_commit;")
        .unwrap();
    let (receipt, ack) = receiver.receive_and_ack(&route, &wire, &signer, 6).unwrap();
    assert_eq!(receipt, Receipt::Inserted);
    assert_eq!(ack.len(), ACK_LEN);
    assert_eq!(observer.recent(ROOM, CHANNEL, 2, 6).unwrap().len(), 1);
}

#[test]
fn another_handle_renewing_the_same_epoch_invalidates_old_receipts() {
    let r = roster();
    let (dir, mut receiver) = setup(&r);
    let (_other_dir, mut sender) = setup(&r);
    let mut control = Store::open(&dir.path().join("db")).unwrap();
    let route = link(PEER, OWNER);
    let signer = key(PEER[0]);
    let old = message(&r, 6, "before renewal", 4);
    sender.enqueue(&old, &[PEER], 4).unwrap();
    let (_, old_ack) = receiver
        .receive_and_ack(&route, &old.encode(), &signer, 5)
        .unwrap();
    let now = r.valid_until();
    let renewed = r.renew(&key(OWNER[0]), now).unwrap();
    assert_eq!(renewed.room().epoch, r.room().epoch);
    control.install_roster(&renewed, now).unwrap();
    sender.install_roster(&renewed, now).unwrap();
    assert!(receiver
        .receive_and_ack(&route, &old.encode(), &signer, now)
        .is_err());
    assert!(sender
        .apply_ack(&link(OWNER, PEER), &old.encode(), &old_ack, now)
        .is_err());
    let fresh = message(&renewed, 7, "after renewal", now);
    sender.enqueue(&fresh, &[PEER], now).unwrap();
    let (_, fresh_ack) = receiver
        .receive_and_ack(&route, &fresh.encode(), &signer, now)
        .unwrap();
    assert!(sender
        .apply_ack(&link(OWNER, PEER), &fresh.encode(), &fresh_ack, now)
        .unwrap());
}
