//! Synthetic vault only. No OS credentials or on-disk backend.
use super::*;
use pigeon_core::Role;
use std::sync::{Arc, Mutex};

type Record = Zeroizing<[u8; LEN]>;

#[derive(Default)]
struct State {
    record: Option<(Scope, Record)>,
    read_len: Option<usize>,
    unavailable: bool,
}

#[derive(Default, Clone)]
struct Memory(Arc<Mutex<State>>);

impl Memory {
    fn vault(&self) -> Vault {
        Vault {
            backend: Box::new(self.clone()),
        }
    }
}

impl Backend for Memory {
    fn insert(&mut self, scope: Scope, bytes: &[u8; LEN]) -> Result<(), Error> {
        let mut db = self.0.lock().unwrap();
        if db.unavailable {
            return Err(Error::Unavailable);
        }
        if db.record.is_some() {
            return Err(Error::AlreadyExists);
        }
        let mut stored = Zeroizing::new([0; LEN]);
        stored.copy_from_slice(bytes);
        db.record = Some((scope, stored));
        Ok(())
    }
    fn read(&mut self, scope: Scope, dst: &mut [u8; LEN]) -> Result<usize, Error> {
        let db = self.0.lock().unwrap();
        if db.unavailable {
            return Err(Error::Unavailable);
        }
        let (current, bytes) = db.record.as_ref().ok_or(Error::Missing)?;
        if scope != *current {
            return Err(Error::Missing);
        }
        dst.copy_from_slice(&bytes[..]);
        Ok(db.read_len.unwrap_or(LEN))
    }
}

#[test]
fn concurrent_setup_never_replaces_an_existing_pin() {
    let memory = Memory::default();
    let scope = Scope::generate().unwrap();
    let (mut first, mut second) = (memory.vault(), memory.vault());
    let a = std::thread::spawn(move || first.create(scope).map(|id| id.pin()));
    let b = std::thread::spawn(move || second.create(scope).map(|id| id.pin()));
    let pin = match (a.join().unwrap(), b.join().unwrap()) {
        (Ok(pin), Err(Error::AlreadyExists)) | (Err(Error::AlreadyExists), Ok(pin)) => pin,
        _ => panic!("expected one creator"),
    };
    assert_ne!(pin.signing, pin.transport);
    assert_eq!(memory.vault().open(pin).unwrap().pin(), pin);
}

#[test]
fn missing_unavailable_and_unconfirmed_never_rotate() {
    let memory = Memory::default();
    let scope = Scope::generate().unwrap();
    let mut vault = memory.vault();
    let missing = Pin {
        scope,
        signing: [1; 32],
        transport: [2; 32],
    };
    assert!(matches!(vault.open(missing), Err(Error::Missing)));
    assert!(memory.0.lock().unwrap().record.is_none());
    memory.0.lock().unwrap().unavailable = true;
    assert!(matches!(vault.create(scope), Err(Error::Unavailable)));
    assert!(memory.0.lock().unwrap().record.is_none());
    memory.0.lock().unwrap().unavailable = false;
    memory.0.lock().unwrap().read_len = Some(LEN - 1);
    let Err(Error::Unconfirmed(pin)) = vault.create(scope) else {
        panic!("must not trust a truncated read-back");
    };
    assert!(matches!(vault.create(scope), Err(Error::AlreadyExists)));
    for n in [0, LEN - 1, LEN + 1, usize::MAX] {
        memory.0.lock().unwrap().read_len = Some(n);
        assert!(matches!(vault.open(pin), Err(Error::Invalid)));
    }
    memory.0.lock().unwrap().read_len = None;
    memory.0.lock().unwrap().unavailable = true;
    assert!(matches!(vault.open(pin), Err(Error::Unavailable)));
    memory.0.lock().unwrap().unavailable = false;
    assert_eq!(vault.open(pin).unwrap().pin(), pin);
}

#[test]
fn refuse_wrong_scope_swapped_reused_zero_or_replaced_seeds() {
    let memory = Memory::default();
    let mut vault = memory.vault();
    let pin = vault.create(Scope::generate().unwrap()).unwrap().pin();
    let wrong = Pin {
        scope: Scope::generate().unwrap(),
        ..pin
    };
    assert!(matches!(vault.open(wrong), Err(Error::Missing)));
    let swapped = Pin {
        signing: pin.transport,
        transport: pin.signing,
        ..pin
    };
    assert!(matches!(vault.open(swapped), Err(Error::Mismatch)));
    let mutate = |f: fn(&mut [u8; LEN])| {
        let mut guard = memory.0.lock().unwrap();
        let (_, record) = guard.record.as_mut().unwrap();
        let mut backup = Zeroizing::new([0u8; LEN]);
        backup.copy_from_slice(&record[..]);
        f(record);
        drop(guard);
        assert!(matches!(
            memory.vault().open(pin),
            Err(Error::Invalid | Error::Mismatch)
        ));
        memory.0.lock().unwrap().record = Some((pin.scope, backup));
    };
    mutate(|r| r[0] ^= 1);
    mutate(|r| r[8] ^= 1);
    mutate(|r| r[9] ^= 1);
    mutate(|r| r.swap(25, 58));
    mutate(|r| r[26..58].fill(0));
    mutate(|r| r[59..].fill(0));
    mutate(|r| r.copy_within(26..58, 59));
    mutate(|r| r[26] ^= 1);
    mutate(|r| r[59] ^= 1);
    mutate(|r| {
        for n in 0..32 {
            r.swap(26 + n, 59 + n);
        }
    });
    assert_eq!(vault.open(pin).unwrap().pin(), pin);
}

#[test]
fn typed_signing_uses_only_its_pinned_transport_identity() {
    // A dependency feature change must not silently remove this guarantee.
    fn requires_wipe<T: zeroize::ZeroizeOnDrop>() {}
    requires_wipe::<SigningKey>();

    let mut vault = Memory::default().vault();
    let pin = vault.create(Scope::generate().unwrap()).unwrap().pin();
    let identity = vault.open(pin).unwrap();
    let room = Room {
        room_id: [1; 16],
        owner_id: [2; 16],
        owner_key: pin.signing,
        epoch: 1,
        expires_at: 100,
    };
    let lease = Lease {
        room_id: room.room_id,
        author_id: room.owner_id,
        device: pin.transport,
        signing_key: pin.signing,
        role: Role::Owner,
        epoch: 1,
        issued_at: 1,
        expires_at: 90,
    };
    let other = Memory::default()
        .vault()
        .create(Scope::generate().unwrap())
        .unwrap()
        .pin();
    for other_lease in [
        Lease {
            device: other.transport,
            ..lease
        },
        Lease {
            device: pin.signing,
            ..lease
        },
        Lease {
            device: other.transport,
            signing_key: pin.transport,
            role: Role::Member,
            author_id: [3; 16],
            ..lease
        },
        Lease {
            device: other.signing,
            signing_key: other.signing,
            role: Role::Member,
            author_id: [3; 16],
            ..lease
        },
    ] {
        assert_eq!(
            identity.issue(&room, other_lease, 1),
            Err(pigeon_core::Error::Identity)
        );
    }
    let cert = identity.issue(&room, lease, 1).unwrap();
    let event = Event {
        room_id: room.room_id,
        channel_id: [4; 16],
        author_id: room.owner_id,
        device: pin.transport,
        event_id: [5; 16],
        author_seq: 1,
        lamport: 1,
        created_at: 2,
        epoch: 1,
        reply_to: None,
        body: "synthetic".to_owned(),
    };
    assert!(
        identity
            .seal(
                &room,
                &cert,
                Event {
                    device: other.transport,
                    ..event.clone()
                },
                2
            )
            .is_err()
    );
    let signed = identity.seal(&room, &cert, event.clone(), 2).unwrap();
    let verified = room
        .open(&signed.encode(), pin.transport, event.channel_id, 2)
        .unwrap();
    assert_eq!(verified.event().body, event.body);
    assert!(
        room.open(&signed.encode(), pin.signing, event.channel_id, 2)
            .is_err()
    );
}

mod vector;

#[test]
fn reopen_v1_record_with_the_public_pin_used_by_iroh() {
    // Use the literal v1 layout, independent of the current encoder offsets.
    let scope = Scope::new([8; 16]).unwrap();
    let expected = Pin {
        scope,
        signing: vector::SIGN_PUBLIC,
        transport: vector::DEVICE_PUBLIC,
    };
    let mut record = Zeroizing::new([0u8; 91]);
    record[..9].copy_from_slice(b"PGVAULT\0\x01");
    record[9..25].copy_from_slice(&scope.id());
    record[25] = 1;
    record[26..58].copy_from_slice(&vector::SIGN_SEED);
    record[58] = 2;
    record[59..].copy_from_slice(&vector::DEVICE_SEED);
    let memory = Memory::default();
    memory.0.lock().unwrap().record = Some((scope, record));
    assert_eq!(memory.vault().open(expected).unwrap().pin(), expected);
    // A store that returns another device's valid record must fail closed.
    let wrong_scope = Scope::new([9; 16]).unwrap();
    memory.0.lock().unwrap().record.as_mut().unwrap().0 = wrong_scope;
    assert!(matches!(
        memory.vault().open(Pin {
            scope: wrong_scope,
            ..expected
        }),
        Err(Error::Invalid)
    ));
}
