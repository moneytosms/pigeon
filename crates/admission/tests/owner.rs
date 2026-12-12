#![cfg(unix)]

use pigeon_admission::{Error, Invite, OwnerAdmission, Review};
use pigeon_core::{Key, Room, SigningKey};
use pigeon_store::{Roster, Store};
use tempfile::TempDir;

fn sk(n: u8) -> SigningKey {
    SigningKey::from_bytes(&[n; 32])
}
fn pk(n: u8) -> Key {
    sk(n).verifying_key().to_bytes()
}

fn setup() -> (TempDir, Store, Room) {
    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::open(&tmp.path().join("state")).unwrap();
    let room = Room {
        room_id: [1; 16],
        owner_id: [2; 16],
        owner_key: pk(3),
        epoch: 1,
        expires_at: 6000,
    };
    store
        .create_room(room.room_id, "test", room.expires_at, 10)
        .unwrap();
    let roster = Roster::new(room, pk(4), &sk(3), 10).unwrap();
    store.install_roster(&roster, 10).unwrap();
    (tmp, store, room)
}

fn review(
    owner: &mut OwnerAdmission<'_>,
    invite: &Invite,
    n: u8,
    now: u64,
) -> Result<Review, Error> {
    let proof = invite.proof([n; 16], pk(n), &sk(n + 1));
    owner.review(invite, pk(n), [n; 16], pk(n + 1), proof, now)
}

#[test]
fn commit_before_release_and_forget_outstanding_invites_on_restart() {
    let (tmp, mut store, room) = setup();
    let key = sk(3);
    let (spent, unused, saved) = {
        let mut session = OwnerAdmission::open(&mut store, room, pk(4), &key, 12).unwrap();
        let issued = session.mint(12, 80).unwrap();
        let unused = session.mint(12, 80).unwrap();
        let first = review(&mut session, &issued, 5, 13).unwrap();
        let second = review(&mut session, &issued, 7, 13).unwrap();
        let after = session.approve(first, 14).unwrap();
        assert!(matches!(
            session.approve(second, 14),
            Err(Error::Unavailable)
        ));
        assert_eq!(after.members().len(), 2);
        assert!(after.lease([5; 16]).is_some());
        (issued, unused, after.encode())
    };
    drop(store);
    let mut db = Store::open(&tmp.path().join("state")).unwrap();
    assert_eq!(db.roster(room.room_id, 15).unwrap().encode(), saved);
    let mut session = OwnerAdmission::open(&mut db, room, pk(4), &key, 15).unwrap();
    assert!(review(&mut session, &spent, 7, 16).is_err());
    assert!(review(&mut session, &unused, 7, 16).is_err());
    let fresh = session.mint(16, 80).unwrap();
    assert!(matches!(
        review(&mut session, &fresh, 5, 17),
        Err(Error::Collision)
    ));
    let candidate = review(&mut session, &fresh, 7, 18).unwrap();
    assert_eq!(session.approve(candidate, 19).unwrap().members().len(), 3);
}

#[test]
fn independently_changed_roster_invalidates_pending_decisions() {
    let (tmp, mut store, room) = setup();
    let mut other = Store::open(&tmp.path().join("state")).unwrap();
    let key = sk(3);
    let mut first = OwnerAdmission::open(&mut store, room, pk(4), &key, 12).unwrap();
    let mut second = OwnerAdmission::open(&mut other, room, pk(4), &key, 12).unwrap();
    let a = first.mint(12, 80).unwrap();
    let b = second.mint(12, 80).unwrap();
    let accepted = review(&mut first, &a, 5, 13).unwrap();
    let waiting = review(&mut second, &b, 7, 13).unwrap();
    let saved = first.approve(accepted, 14).unwrap().encode();
    assert!(second.approve(waiting, 15).is_err());
    assert!(review(&mut second, &b, 7, 16).is_err());
    assert_eq!(other.roster(room.room_id, 17).unwrap().encode(), saved);
}

#[test]
fn owner_identity_lease_and_expiration_are_required() {
    let (_tmp, mut store, room) = setup();
    let key = sk(3);
    assert!(OwnerAdmission::open(&mut store, room, pk(4), &sk(8), 11).is_err());
    assert!(OwnerAdmission::open(&mut store, room, pk(8), &key, 11).is_err());
    assert!(OwnerAdmission::open(&mut store, Room { epoch: 2, ..room }, pk(4), &key, 11).is_err());
    let mut session = OwnerAdmission::open(&mut store, room, pk(4), &key, 12).unwrap();
    assert!(session.mint(12, 5000).is_err());
    let invite = session.mint(12, 20).unwrap();
    let applicant = review(&mut session, &invite, 7, 13).unwrap();
    assert!(session.approve(applicant, 20).is_err());
    assert_eq!(store.roster(room.room_id, 21).unwrap().members().len(), 1);
}
