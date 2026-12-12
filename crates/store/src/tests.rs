use super::*;
use std::os::unix::fs::{symlink, PermissionsExt};
use tempfile::TempDir;

const ROOM: Id = [1; 16];
const CH: Id = [2; 16];
const PEER: Id = [3; 16];
const OTHER: Id = [4; 16];
fn entry(number: u8) -> Entry<'static> {
    Entry {
        room: ROOM,
        channel: CH,
        event: [number; 16],
        author: [6; 16],
        seq: number.into(),
        lamport: number.into(),
        body: "hello pigeon",
        wire: b"signed",
    }
}
fn setup() -> (TempDir, Store) {
    let d = tempfile::tempdir().unwrap();
    let mut s = Store::open(&d.path().join("db")).unwrap();
    s.create_room(ROOM, "room", 101, 1).unwrap();
    s.add_channel(ROOM, CH, "chat", 1).unwrap();
    (d, s)
}
#[test]
fn receipt_survives_reopen_and_replays_never_change_audience() {
    let (d, mut s) = setup();
    assert_eq!(s.write(entry(1), &[PEER], 1), Ok(Receipt::Inserted));
    drop(s);
    let mut s = Store::open(&d.path().join("db")).unwrap();
    assert_eq!(s.pending(ROOM, PEER, 1, 2).unwrap()[0].wire, b"signed");
    assert!(!s.acknowledge(ROOM, OTHER, [1; 16], 2).unwrap());
    assert!(s.acknowledge(ROOM, PEER, [1; 16], 2).unwrap());
    assert_eq!(s.write(entry(1), &[PEER, OTHER], 2), Ok(Receipt::Duplicate));
    for peer in [OTHER, PEER] {
        assert!(s.pending(ROOM, peer, 1, 2).unwrap().is_empty())
    }
    assert_eq!(
        s.write(
            Entry {
                wire: b"different",
                ..entry(1)
            },
            &[],
            2
        ),
        Err(Error::Conflict)
    );
    assert_eq!(
        s.write(Entry { seq: 1, ..entry(2) }, &[], 2),
        Err(Error::Conflict)
    );
    assert_eq!(s.recent(ROOM, CH, 10, 2).unwrap().len(), 1);
}
#[test]
fn room_scoped_literal_search_and_expiry() {
    let (_d, mut s) = setup();
    s.create_room(OTHER, "later", 201, 1).unwrap();
    assert_eq!(
        s.write(
            Entry {
                room: OTHER,
                ..entry(1)
            },
            &[],
            1
        ),
        Err(Error::Unavailable)
    );
    s.add_channel(OTHER, CH, "chat", 1).unwrap();
    s.write(entry(1), &[PEER], 1).unwrap();
    s.write(
        Entry {
            room: OTHER,
            body: "later",
            wire: b"later",
            ..entry(1)
        },
        &[],
        1,
    )
    .unwrap();
    assert!(s.search(OTHER, CH, "hello", 10, 1).unwrap().is_empty());
    assert!(s
        .search(ROOM, CH, "hello OR pigeon", 10, 1)
        .unwrap()
        .is_empty());
    assert!(s.search(ROOM, OTHER, "hello", 10, 1).unwrap().is_empty());
    assert_eq!(s.search(ROOM, CH, "HELLO", 10, 1).unwrap().len(), 1);
    assert_eq!(s.write(entry(2), &[], 101), Err(Error::Unavailable));
    assert!(s.pending(ROOM, PEER, 10, 101).unwrap().is_empty());
    assert!(s.search(ROOM, CH, "hello", 10, 101).unwrap().is_empty());
    assert_eq!(s.purge_expired(101), Ok(1));
    assert_eq!(s.purge_expired(101), Ok(0));
    assert_eq!(s.search(OTHER, CH, "later", 10, 101).unwrap().len(), 1);
    s.0.execute(
        "INSERT INTO lookup(lookup,rank) VALUES('integrity-check',1)",
        [],
    )
    .unwrap();
}
#[test]
fn bounds_and_late_order() {
    let (_d, mut s) = setup();
    for i in [3, 1, 2] {
        s.write(entry(i), &[], 1).unwrap();
    }
    assert_eq!(
        s.recent(ROOM, CH, 2, 1)
            .unwrap()
            .iter()
            .map(|m| m.lamport)
            .collect::<Vec<_>>(),
        [2, 3]
    );
    assert!(s.recent(ROOM, CH, 101, 1).is_err());
    assert!(s.search(ROOM, CH, "*", 1, 1).is_err());
    assert_eq!(s.write(entry(4), &[PEER, PEER], 1), Err(Error::Invalid));
    s.0.execute("UPDATE rooms SET n=50000", []).unwrap();
    assert_eq!(s.write(entry(4), &[PEER], 1), Err(Error::Capacity));
    assert!(s.pending(ROOM, PEER, 1, 1).unwrap().is_empty());
}
#[test]
fn private_paths_and_unknown_schema() {
    let (d, s) = setup();
    let path = d.path().join("db");
    let file = path.join("pigeon.sqlite");
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    s.0.execute_batch("PRAGMA user_version=9").unwrap();
    drop(s);
    assert!(matches!(Store::open(&path), Err(Error::Schema)));
    symlink(&path, d.path().join("link")).unwrap();
    assert!(matches!(
        Store::open(&d.path().join("link")),
        Err(Error::Permissions)
    ));
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(matches!(Store::open(&path), Err(Error::Permissions)));
}

#[test]
fn signed_replay_and_collision_through_public_api() {
    use ed25519_dalek::SigningKey;
    use pigeon_core::{Event, Lease, Role, Room};
    let (dir, mut store) = setup();
    let host = SigningKey::from_bytes(&[7; 32]);
    let author = SigningKey::from_bytes(&[8; 32]);
    let device = SigningKey::from_bytes(&[9; 32]).verifying_key().to_bytes();
    let room = Room {
        room_id: ROOM,
        owner_id: OTHER,
        owner_key: host.verifying_key().to_bytes(),
        epoch: 1,
        expires_at: 101,
    };
    let lease = room
        .issue(
            Lease {
                room_id: ROOM,
                author_id: PEER,
                device,
                signing_key: author.verifying_key().to_bytes(),
                role: Role::Member,
                epoch: 1,
                issued_at: 1,
                expires_at: 60,
            },
            &host,
            1,
        )
        .unwrap();
    let sign = |id, body: &str| {
        room.seal(
            &lease,
            &author,
            Event {
                room_id: ROOM,
                channel_id: CH,
                author_id: PEER,
                device,
                event_id: [id; 16],
                author_seq: 1,
                lamport: 1,
                created_at: 2,
                epoch: 1,
                reply_to: None,
                body: body.to_owned(),
            },
            2,
        )
        .unwrap()
    };
    let first = sign(5, "one");
    assert_eq!(store.enqueue(&first, &[OTHER], 2), Ok(Receipt::Inserted));
    drop(store);
    let mut store = Store::open(&dir.path().join("db")).unwrap();
    let frame = store.pending(ROOM, OTHER, 1, 3).unwrap().remove(0).wire;
    assert_eq!(frame, first.encode());
    let verified = room.open(&frame, device, CH, 3).unwrap();
    assert_eq!(store.persist(&verified, 3), Ok(Receipt::Duplicate));
    assert_eq!(store.persist(&sign(5, "two"), 3), Err(Error::Conflict));
    assert_eq!(store.persist(&sign(6, "three"), 3), Err(Error::Conflict));
    assert_eq!(store.persist(&verified, 60), Err(Error::Unavailable));
    assert_eq!(store.recent(ROOM, CH, 10, 3).unwrap()[0].body, "one");
}

#[test]
fn sqlite_meets_wal_security_floor() {
    // RUSTSEC-2026-0459: verify what actually gets linked, not just the lockfile.
    assert!(
        rusqlite::version_number() >= 3_054_000,
        "SQLite {}",
        rusqlite::version()
    );
}

#[test]
fn trusted_parent_alias_does_not_allow_a_symlink_leaf() {
    let tmp = tempfile::tempdir().unwrap();
    let parent = tmp.path().join("trusted");
    let alias = tmp.path().join("alias");
    let external = tmp.path().join("external");
    for path in [&parent, &external] {
        std::fs::create_dir(path).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    symlink(&parent, &alias).unwrap();
    drop(Store::open(&alias.join("state")).unwrap());
    assert!(parent.join("state/pigeon.sqlite").is_file());
    symlink(&external, parent.join("redirect")).unwrap();
    assert!(matches!(
        Store::open(&alias.join("redirect")),
        Err(Error::Permissions)
    ));
    assert!(!external.join("pigeon.sqlite").exists());
}
