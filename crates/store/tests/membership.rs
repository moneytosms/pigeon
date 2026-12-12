//! Signed roster verification is portable. Only persistence requires an audited filesystem.
#[cfg(unix)]
use pigeon_core::{Event, VerifiedEvent};
use pigeon_core::{Id, Room, SigningKey};
#[cfg(unix)]
use pigeon_store::Receipt;
use pigeon_store::Store;
use pigeon_store::{Error, Member, Roster};
#[cfg(unix)]
use rusqlite::{params, Connection};
use tempfile::TempDir;

#[cfg(not(unix))]
#[test]
fn unsupported_storage_refuses_before_creating_any_files() {
    let parent = TempDir::new().unwrap();
    let dir = parent.path().join("state");
    assert!(matches!(Store::open(&dir), Err(Error::Permissions)));
    assert!(parent.path().read_dir().unwrap().next().is_none());
}

const ROOM: Id = [4; 16];
const CH: Id = [5; 16];
const OWNER: Id = [1; 16];
const MEMBER: Id = [2; 16];
const EXPIRES: u64 = 7000;

fn sk(n: u8) -> SigningKey {
    SigningKey::from_bytes(&[n; 32])
}
fn member(n: u8) -> Member {
    Member {
        member: [n; 16],
        device: sk(100 + n).verifying_key().to_bytes(),
        signing: sk(n).verifying_key().to_bytes(),
    }
}
fn room() -> Room {
    Room {
        room_id: ROOM,
        owner_id: OWNER,
        owner_key: member(1).signing,
        epoch: 1,
        expires_at: EXPIRES,
    }
}
fn start() -> Roster {
    Roster::new(room(), member(1).device, &sk(1), 1).unwrap()
}
fn pair() -> Roster {
    start().admit(member(2), &sk(1), 2).unwrap()
}
#[cfg(unix)]
fn state() -> (TempDir, Store) {
    let d = tempfile::tempdir().unwrap();
    let mut s = Store::open(&d.path().join("state")).unwrap();
    s.create_room(ROOM, "team", EXPIRES, 1).unwrap();
    s.add_channel(ROOM, CH, "general", 1).unwrap();
    (d, s)
}
#[cfg(unix)]
fn event(r: &Roster, who: u8, n: u8, now: u64) -> VerifiedEvent {
    let author = member(who);
    r.room()
        .seal(
            r.lease(author.member).unwrap(),
            &sk(who),
            Event {
                room_id: ROOM,
                channel_id: CH,
                device: author.device,
                author_id: author.member,
                event_id: [n; 16],
                author_seq: n.into(),
                lamport: n.into(),
                created_at: now,
                epoch: r.room().epoch,
                reply_to: None,
                body: "hello".into(),
            },
            now,
        )
        .unwrap()
}

#[test]
fn signed_snapshot_binds_room_owner_time_and_canonical_contents() {
    let r = pair();
    let wire = r.encode();
    let decoded = Roster::decode(&wire, room(), 2).unwrap();
    assert_eq!(decoded.encode(), wire);
    assert_eq!(decoded.members(), &[member(1), member(2)]);
    assert_eq!(decoded.revision(), 2);
    assert_eq!(decoded.valid_until(), 3601);
    assert_eq!(r.lease(OWNER), start().lease(OWNER));
    assert_eq!(r.lease([9; 16]), None);
    for bad in [
        Room {
            room_id: CH,
            ..room()
        },
        Room {
            owner_id: MEMBER,
            ..room()
        },
        Room {
            owner_key: member(2).signing,
            ..room()
        },
        Room { epoch: 2, ..room() },
        Room {
            expires_at: EXPIRES + 1,
            ..room()
        },
    ] {
        assert!(Roster::decode(&wire, bad, 2).is_err());
    }
    for i in [0, 8, 60, 87, 100, 200, wire.len() - 1] {
        let mut corrupted = wire.clone();
        corrupted[i] ^= 1;
        assert!(Roster::decode(&corrupted, room(), 2).is_err());
    }
    assert!(Roster::decode(&wire[..wire.len() - 1], room(), 2).is_err());
    assert!(Roster::decode(&[0; 4097], room(), 2).is_err());
    assert!(Roster::decode(&wire, room(), 1).is_err());
    assert!(Roster::decode(&wire, room(), 3601).is_err());
}

#[test]
fn only_owner_can_issue_and_no_duplicate_member_or_key_can_join() {
    let mut r = pair();
    assert!(r.admit(member(3), &sk(2), 3).is_err());
    assert!(r.revoke(MEMBER, &sk(2), 3).is_err());
    assert!(r.revoke(OWNER, &sk(1), 3).is_err());
    assert!(r.revoke([5; 16], &sk(1), 3).is_err());
    for bad in [
        member(2),
        Member {
            member: MEMBER,
            ..member(3)
        },
        Member {
            member: [0; 16],
            ..member(3)
        },
        Member {
            signing: member(2).device,
            ..member(3)
        },
        Member {
            device: member(1).signing,
            ..member(3)
        },
    ] {
        assert!(r.admit(bad, &sk(1), 3).is_err());
    }
    for i in 3..=10 {
        r = r.admit(member(i), &sk(1), 3).unwrap();
    }
    assert!(matches!(
        r.admit(member(11), &sk(1), 3),
        Err(Error::Capacity)
    ));
}

#[cfg(unix)]
#[test]
fn atomic_revoke_removes_deliveries_and_refuses_old_grants_across_restart() {
    let (d, mut s) = state();
    let path = d.path().join("state");
    let r = pair().admit(member(3), &sk(1), 3).unwrap();
    s.install_roster(&r, 3).unwrap();
    let stale = event(&r, 2, 2, 3);
    let owner_msg = event(&r, 1, 1, 3);
    let mut other = Store::open(&path).unwrap();
    assert_eq!(
        other.enqueue(&owner_msg, &[MEMBER, [3; 16]], 3),
        Ok(Receipt::Inserted)
    );
    let fresh = r.revoke(MEMBER, &sk(1), 4).unwrap();
    s.install_roster(&fresh, 4).unwrap();
    s.install_roster(&fresh, 4).unwrap();
    assert_eq!(other.persist(&stale, 4), Err(Error::Unavailable));
    assert!(other.enqueue(&owner_msg, &[MEMBER], 4).is_err());
    drop(s);
    drop(other);
    let mut s = Store::open(&path).unwrap();
    for id in [MEMBER, [3; 16]] {
        assert!(s.pending(ROOM, id, 1, 4).unwrap().is_empty());
    }
    assert_eq!(s.recent(ROOM, CH, 10, 4).unwrap().len(), 1);
    assert_eq!(s.roster(ROOM, 4).unwrap().room().epoch, 2);
    assert_eq!(s.roster(ROOM, 4).unwrap().lease(MEMBER), None);
    assert_eq!(s.install_roster(&r, 4), Err(Error::Conflict));
    assert_eq!(s.persist(&stale, 4), Err(Error::Unavailable));
    let new = event(&fresh, 1, 3, 5);
    assert_eq!(s.enqueue(&new, &[MEMBER], 5), Err(Error::Unavailable));
    assert_eq!(s.enqueue(&new, &[[3; 16]], 5), Ok(Receipt::Inserted));
    assert!(s.roster(ROOM, 4).is_err());
}

#[cfg(unix)]
#[test]
fn no_history_for_newcomers_and_fail_closed_on_fork_or_replaced_owner() {
    let (_d, mut s) = state();
    let r = pair();
    let before = event(&r, 1, 1, 2);
    let three = r.admit(member(3), &sk(1), 3).unwrap();
    s.install_roster(&three, 3).unwrap();
    let fork = r.admit(member(4), &sk(1), 3).unwrap();
    assert_eq!(s.install_roster(&fork, 3), Err(Error::Conflict));
    let forged_host = Roster::new(
        Room {
            owner_key: member(7).signing,
            ..room()
        },
        member(7).device,
        &sk(7),
        3,
    )
    .unwrap();
    assert_eq!(s.install_roster(&forged_host, 3), Err(Error::Conflict));
    assert_eq!(s.enqueue(&before, &[[3; 16]], 3), Err(Error::Unavailable));
    assert_eq!(s.enqueue(&before, &[MEMBER], 3), Ok(Receipt::Inserted));
    assert_eq!(s.enqueue(&before, &[OWNER], 3), Err(Error::Unavailable));
    assert_eq!(
        s.persist(&event(&fork, 4, 3, 3), 3),
        Err(Error::Unavailable)
    );
    assert!(s.pending(ROOM, [3; 16], 1, 3).unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn lease_expiry_requires_live_owner_renewal_never_revives_expired_room() {
    let (d, mut s) = state();
    let r = pair();
    s.install_roster(&r, 3).unwrap();
    assert!(r.renew(&sk(1), 10).is_err());
    s.enqueue(&event(&r, 1, 1, 3), &[MEMBER], 3).unwrap();
    drop(s);
    let mut s = Store::open(&d.path().join("state")).unwrap();
    assert!(s.roster(ROOM, 3601).is_err());
    assert!(matches!(
        s.pending(ROOM, MEMBER, 1, 3601),
        Err(Error::Unavailable)
    ));
    assert!(s.owner_roster(ROOM, &sk(2), 3601).is_err());
    let expired = s.owner_roster(ROOM, &sk(1), 3601).unwrap();
    assert!(expired.admit(member(3), &sk(1), 3601).is_err());
    let next = expired.renew(&sk(1), 3601).unwrap();
    assert_eq!(next.valid_until(), EXPIRES);
    s.install_roster(&next, 3601).unwrap();
    assert!(s.pending(ROOM, MEMBER, 1, 3601).unwrap().is_empty());
    assert_eq!(
        s.enqueue(&event(&next, 1, 2, 3601), &[MEMBER], 3601),
        Ok(Receipt::Inserted)
    );
    assert!(s.owner_roster(ROOM, &sk(1), EXPIRES).is_err());
    assert!(next.renew(&sk(1), EXPIRES).is_err());
    assert_eq!(s.purge_expired(EXPIRES), Ok(1));
    assert!(s.roster(ROOM, 3601).is_err());
}

#[cfg(unix)]
#[test]
fn migration_keeps_local_history_private_and_detects_corrupt_state() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("state");
    let sql_path = path.join("pigeon.sqlite");
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&path)
        .unwrap();
    std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&sql_path)
        .unwrap();
    let conn = Connection::open(&sql_path).unwrap();
    conn.execute_batch(include_str!("../src/schema.sql"))
        .unwrap();
    conn.execute(
        "INSERT INTO rooms(room,name,expires) VALUES(?, 'old', ?)",
        params![ROOM, EXPIRES as i64],
    )
    .unwrap();
    drop(conn);
    let mut s = Store::open(&path).unwrap();
    let r = pair();
    s.add_channel(ROOM, CH, "general", 1).unwrap();
    s.persist(&event(&r, 1, 1, 2), 2).unwrap();
    assert_eq!(s.install_roster(&r, 2), Err(Error::Conflict));
    assert_eq!(s.recent(ROOM, CH, 1, 2).unwrap().len(), 1);
    let (d, mut s) = state();
    s.install_roster(&r, 2).unwrap();
    let conn = Connection::open(d.path().join("state/pigeon.sqlite")).unwrap();
    conn.execute("UPDATE rooms SET roster=zeroblob(200)", [])
        .unwrap();
    assert!(s.roster(ROOM, 2).is_err());
    assert!(s.persist(&event(&r, 1, 2, 2), 2).is_err());
}

#[cfg(unix)]
#[test]
fn admission_cas_and_redeemed_tag_survive_reopen() {
    let (d, mut s) = state();
    let r = start();
    s.install_roster(&r, 1).unwrap();
    let path = d.path().join("state");
    let mut other = Store::open(&path).unwrap();
    let next = s.admit_once(&r, member(2), &sk(1), 2, &[1; 64]).unwrap();
    assert!(matches!(
        other.admit_once(&r, member(3), &sk(1), 2, &[2; 64]),
        Err(Error::Conflict)
    ));
    drop(s);
    drop(other);
    let mut s = Store::open(&path).unwrap();
    assert!(matches!(
        s.admit_once(&next, member(3), &sk(1), 3, &[1; 64]),
        Err(Error::Conflict)
    ));
    let latest = s.admit_once(&next, member(3), &sk(1), 3, &[2; 64]).unwrap();
    assert_eq!(latest.members(), &[member(1), member(2), member(3)]);
    assert_eq!(s.roster(ROOM, 3).unwrap().encode(), latest.encode());
    assert_eq!(s.purge_expired(EXPIRES), Ok(1));
    let db = Connection::open(path.join("pigeon.sqlite")).unwrap();
    assert_eq!(
        db.query_row("SELECT count(*) FROM redeemed_invites", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[cfg(unix)]
#[test]
fn admission_and_revocation_roll_back_completely_when_commit_fails() {
    let (d, mut s) = state();
    let r = pair();
    s.install_roster(&r, 2).unwrap();
    s.enqueue(&event(&r, 1, 1, 2), &[MEMBER], 2).unwrap();
    let conn = Connection::open(d.path().join("state/pigeon.sqlite")).unwrap();
    conn.execute_batch("CREATE TRIGGER simulate_interruption BEFORE UPDATE OF roster ON rooms BEGIN SELECT RAISE(ABORT,'synthetic failure'); END").unwrap();
    let next = r.revoke(MEMBER, &sk(1), 3).unwrap();
    assert_eq!(s.install_roster(&next, 3), Err(Error::Database));
    assert!(matches!(
        s.admit_once(&r, member(3), &sk(1), 3, &[11; 64]),
        Err(Error::Database)
    ));
    drop(s);
    conn.execute_batch("DROP TRIGGER simulate_interruption")
        .unwrap();
    drop(conn);
    let mut s = Store::open(&d.path().join("state")).unwrap();
    assert_eq!(s.roster(ROOM, 3).unwrap().encode(), r.encode());
    assert_eq!(s.pending(ROOM, MEMBER, 1, 3).unwrap().len(), 1);
    s.admit_once(&r, member(3), &sk(1), 3, &[11; 64]).unwrap();
    assert_eq!(s.pending(ROOM, MEMBER, 1, 3).unwrap().len(), 1);
}

// Guard against treating two anonymous in-memory handles as an equivalent
// substitute for Scratch's shared file, WAL and durable commit receipts.
#[test]
fn memory_connections_cannot_supply_the_pair_store_contract() {
    let sender = rusqlite::Connection::open_in_memory().unwrap();
    let inbox = rusqlite::Connection::open_in_memory().unwrap();
    let mode: String = sender
        .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "memory");
    sender
        .execute_batch("CREATE TABLE probe (n INTEGER)")
        .unwrap();
    let seen: bool = inbox
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='probe')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!seen);
}
