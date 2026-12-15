//! Where this device's 32-byte room signing seed lives.
//!
//! By default the seed stays in `identity`, as before. With adoption turned
//! on (`PIGEON_KEYCHAIN=1`) and a working OS secret store, a new or legacy
//! seed moves there and the database keeps only a reference: a random account
//! name, the public key and a `pending` or `active` state.
//!
//! The rules, in order of safety:
//! - An `active` reference is never replaced. If the store cannot return the
//!   matching seed, opening fails with [`DeviceKeyError`] and no new identity
//!   is made, because a new identity would silently cut this device out of
//!   every room it belongs to.
//! - A legacy seed is deleted from the database only in the same transaction
//!   that marks the reference `active`, and only after the store returned the
//!   exact seed. A crash at any point leaves either the database seed or a
//!   `pending` reference that the next start finishes or abandons.
//! - When the store is missing, locked or refuses, Pigeon keeps using the
//!   database seed as before.
//!
//! See `docs/identity.md`.
use crate::db::Fallible;
use pigeon_keychain::{Error as StoreError, Store};
use pigeon_room_wire::SigningKey;
use rusqlite::{Connection, OptionalExtension, params};
use std::fmt;
use zeroize::Zeroizing;

/// Opening a store returns a fresh handle or why there is none.
pub(crate) type OpenStore<'a> = &'a dyn Fn() -> Result<Box<dyn Store>, StoreError>;

/// The device key exists but cannot be used. Never recovered by making a new
/// identity.
#[derive(Debug)]
pub struct DeviceKeyError(pub String);
impl fmt::Display for DeviceKeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "device key unavailable: {}", self.0)
    }
}
impl std::error::Error for DeviceKeyError {}

fn fail<T>(why: impl Into<String>) -> Fallible<T> {
    Err(Box::new(DeviceKeyError(why.into())))
}

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS device_key(
    id INTEGER PRIMARY KEY CHECK(id=1),
    account TEXT NOT NULL,
    public BLOB NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('pending','active'))
);";

pub(crate) const KEYCHAIN: &str = "OS secret store";
pub(crate) const DATABASE: &str = "room database";

pub(crate) struct Loaded {
    pub seed: Zeroizing<[u8; 32]>,
    /// "OS secret store" or "room database".
    pub store: &'static str,
}

fn public(seed: &[u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(seed).verifying_key().to_bytes()
}

fn account() -> Fallible<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| "entropy")?;
    Ok(pigeon_room_wire::hex(&bytes))
}

fn exact(secret: &[u8]) -> Option<Zeroizing<[u8; 32]>> {
    let mut seed = Zeroizing::new([0u8; 32]);
    if secret.len() != 32 {
        return None;
    }
    seed.copy_from_slice(secret);
    Some(seed)
}

/// Read the item and check it is the seed for `public`.
fn fetch(store: &dyn Store, account: &str, want: &[u8]) -> Result<Zeroizing<[u8; 32]>, String> {
    let secret = store.read(account).map_err(|e| e.to_string())?;
    let seed = exact(&secret).ok_or("stored key has the wrong length")?;
    if public(&seed)[..] != *want {
        return Err("stored key does not match this device".into());
    }
    Ok(seed)
}

/// Copy `seed` to the store under `account` and confirm it reads back.
/// Returns whether this call created the item, so a failure can remove only
/// what it made.
fn place(store: &dyn Store, account: &str, seed: &[u8; 32]) -> Result<(), (String, bool)> {
    let created = match store.insert(account, seed) {
        Ok(()) => true,
        Err(StoreError::Exists) => false,
        Err(e) => return Err((e.to_string(), false)),
    };
    fetch(store, account, &public(seed))
        .map(|_| ())
        .map_err(|e| (e, created))
}

fn reference(db: &Connection) -> Fallible<Option<(String, Vec<u8>, String)>> {
    Ok(db
        .query_row(
            "SELECT account,public,state FROM device_key WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?)
}

fn legacy(db: &Connection) -> Fallible<Option<Zeroizing<[u8; 32]>>> {
    let seed = db
        .query_row("SELECT seed FROM identity WHERE id=1", [], |r| {
            r.get::<_, Vec<u8>>(0)
        })
        .optional()?
        .map(Zeroizing::new);
    match seed {
        None => Ok(None),
        Some(s) => exact(&s).map(Some).ok_or_else(|| "corrupt seed".into()),
    }
}

/// Finish a migration or creation whose reference row is already `pending`.
/// On success the reference is `active` and the legacy seed is gone.
fn finish(
    db: &Connection,
    store: &dyn Store,
    account: &str,
    seed: &[u8; 32],
) -> Result<(), String> {
    if let Err((why, created)) = place(store, account, seed) {
        if created {
            let _ = store.delete(account);
        }
        return Err(why);
    }
    let tx = db.unchecked_transaction().map_err(|e| e.to_string())?;
    tx.execute(
        "UPDATE device_key SET state='active' WHERE id=1 AND account=? AND state='pending'",
        [account],
    )
    .map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM identity", [])
        .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())
}

/// Load this device's seed, moving it to the OS store when `adopt` is set.
/// `open` is called only when a store is actually needed.
pub(crate) fn load(db: &Connection, adopt: bool, open: OpenStore) -> Fallible<Loaded> {
    let database = |seed| Loaded {
        seed,
        store: DATABASE,
    };
    let keychain = |seed| Loaded {
        seed,
        store: KEYCHAIN,
    };
    let old = legacy(db)?;
    match (reference(db)?, old) {
        (Some((_, _, state)), Some(_)) if state == "active" => {
            fail("a seed is in both the database and the OS secret store")
        }
        (Some((account, want, state)), None) if state == "active" => {
            let store = open().or_else(|e| fail(format!("{e}")))?;
            match fetch(store.as_ref(), &account, &want) {
                Ok(seed) => Ok(keychain(seed)),
                Err(why) => fail(format!("{} ({why})", store.name())),
            }
        }
        (Some((account, want, _)), Some(seed)) => {
            // An interrupted migration. The database seed is still the truth.
            if public(&seed)[..] != want[..] {
                return fail("an unfinished migration names another key");
            }
            if adopt
                && let Ok(store) = open()
                && finish(db, store.as_ref(), &account, &seed).is_ok()
            {
                return Ok(keychain(seed));
            }
            Ok(database(seed))
        }
        (Some((account, want, _)), None) => {
            // An interrupted first start. The seed was never handed out, so it
            // is safe to finish it or drop it, unless rooms already exist.
            let rooms: bool =
                db.query_row("SELECT EXISTS(SELECT 1 FROM rooms)", [], |r| r.get(0))?;
            if let Ok(store) = open() {
                if let Ok(seed) = fetch(store.as_ref(), &account, &want) {
                    db.execute("UPDATE device_key SET state='active' WHERE id=1", [])?;
                    return Ok(keychain(seed));
                }
                if rooms {
                    return fail("an unfinished key has rooms but is not in the OS secret store");
                }
                let _ = store.delete(&account);
            } else if rooms {
                return fail("an unfinished key has rooms but no OS secret store is available");
            }
            db.execute("DELETE FROM device_key", [])?;
            create(db, adopt, open)
        }
        (None, Some(seed)) => {
            if !adopt {
                return Ok(database(seed));
            }
            let Ok(store) = open() else {
                return Ok(database(seed));
            };
            let account = account()?;
            db.execute(
                "INSERT INTO device_key VALUES(1,?,?,'pending')",
                params![account, &public(&seed)[..]],
            )?;
            if finish(db, store.as_ref(), &account, &seed).is_ok() {
                return Ok(keychain(seed));
            }
            db.execute("DELETE FROM device_key WHERE state='pending'", [])?;
            Ok(database(seed))
        }
        (None, None) => create(db, adopt, open),
    }
}

fn create(db: &Connection, adopt: bool, open: OpenStore) -> Fallible<Loaded> {
    let mut seed = Zeroizing::new([0u8; 32]);
    getrandom::fill(&mut seed[..]).map_err(|_| "entropy")?;
    if adopt && let Ok(store) = open() {
        let account = account()?;
        db.execute(
            "INSERT INTO device_key VALUES(1,?,?,'pending')",
            params![account, &public(&seed)[..]],
        )?;
        if finish(db, store.as_ref(), &account, &seed).is_ok() {
            return Ok(Loaded {
                seed,
                store: KEYCHAIN,
            });
        }
        db.execute("DELETE FROM device_key WHERE state='pending'", [])?;
    }
    db.execute("INSERT INTO identity VALUES(1,?)", [&seed[..]])?;
    Ok(Loaded {
        seed,
        store: DATABASE,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    /// An in-memory store. `fail` makes every call report Denied; `drop_reads`
    /// makes reads report Missing (an item lost outside Pigeon).
    #[derive(Default, Clone)]
    struct Mem {
        items: Arc<Mutex<HashMap<String, Vec<u8>>>>,
        fail: Arc<Mutex<bool>>,
        corrupt: Arc<Mutex<bool>>,
    }
    impl Store for Mem {
        fn name(&self) -> &'static str {
            "test store"
        }
        fn insert(&self, account: &str, secret: &[u8]) -> Result<(), StoreError> {
            if *self.fail.lock().unwrap() {
                return Err(StoreError::Denied("locked".into()));
            }
            let mut items = self.items.lock().unwrap();
            if items.contains_key(account) {
                return Err(StoreError::Exists);
            }
            let mut v = secret.to_vec();
            if *self.corrupt.lock().unwrap() {
                v[0] ^= 1;
            }
            items.insert(account.into(), v);
            Ok(())
        }
        fn read(&self, account: &str) -> Result<Zeroizing<Vec<u8>>, StoreError> {
            if *self.fail.lock().unwrap() {
                return Err(StoreError::Denied("locked".into()));
            }
            self.items
                .lock()
                .unwrap()
                .get(account)
                .map(|v| Zeroizing::new(v.clone()))
                .ok_or(StoreError::Missing)
        }
        fn delete(&self, account: &str) -> Result<(), StoreError> {
            self.items.lock().unwrap().remove(account);
            Ok(())
        }
    }

    fn db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE identity(id INTEGER PRIMARY KEY CHECK(id=1),seed BLOB NOT NULL);
             CREATE TABLE rooms(id TEXT PRIMARY KEY);",
        )
        .unwrap();
        db.execute_batch(SCHEMA).unwrap();
        db
    }
    fn with(m: &Mem) -> impl Fn() -> Result<Box<dyn Store>, StoreError> + '_ {
        move || Ok(Box::new(m.clone()) as Box<dyn Store>)
    }
    fn none() -> Result<Box<dyn Store>, StoreError> {
        Err(StoreError::Unavailable("none".into()))
    }
    fn count(db: &Connection, table: &str) -> i64 {
        db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn new_device_goes_to_the_store_and_reloads() {
        let (db, m) = (db(), Mem::default());
        let a = load(&db, true, &with(&m)).unwrap();
        assert_eq!(a.store, KEYCHAIN);
        assert_eq!(count(&db, "identity"), 0);
        assert_eq!(m.items.lock().unwrap().len(), 1);
        let b = load(&db, true, &with(&m)).unwrap();
        assert_eq!(*a.seed, *b.seed);
        // Turning adoption off never hides an active key.
        let c = load(&db, false, &with(&m)).unwrap();
        assert_eq!(*a.seed, *c.seed);
    }

    #[test]
    fn no_store_or_opt_out_keeps_the_database() {
        let (db, m) = (db(), Mem::default());
        let a = load(&db, true, &none).unwrap();
        assert_eq!(a.store, DATABASE);
        let b = load(&db, false, &with(&m)).unwrap();
        assert_eq!((b.store, *b.seed), (DATABASE, *a.seed));
        assert!(m.items.lock().unwrap().is_empty());
    }

    #[test]
    fn legacy_seed_migrates_once_and_keeps_identity() {
        let (db, m) = (db(), Mem::default());
        let a = load(&db, false, &none).unwrap();
        let b = load(&db, true, &with(&m)).unwrap();
        assert_eq!((b.store, *b.seed), (KEYCHAIN, *a.seed));
        assert_eq!(count(&db, "identity"), 0);
        let c = load(&db, true, &with(&m)).unwrap();
        assert_eq!(*c.seed, *a.seed);
    }

    #[test]
    fn locked_store_leaves_the_seed_in_place() {
        let (db, m) = (db(), Mem::default());
        let a = load(&db, false, &none).unwrap();
        *m.fail.lock().unwrap() = true;
        let b = load(&db, true, &with(&m)).unwrap();
        assert_eq!((b.store, *b.seed), (DATABASE, *a.seed));
        assert_eq!(count(&db, "identity"), 1);
        assert_eq!(count(&db, "device_key"), 0);
    }

    #[test]
    fn readback_mismatch_removes_the_item_and_keeps_the_database() {
        let (db, m) = (db(), Mem::default());
        let a = load(&db, false, &none).unwrap();
        *m.corrupt.lock().unwrap() = true;
        let b = load(&db, true, &with(&m)).unwrap();
        assert_eq!((b.store, *b.seed), (DATABASE, *a.seed));
        assert!(m.items.lock().unwrap().is_empty());
        assert_eq!(count(&db, "device_key"), 0);
    }

    #[test]
    fn interrupted_migration_resumes() {
        let (db, m) = (db(), Mem::default());
        let a = load(&db, false, &none).unwrap();
        // Crash after the pending row and the store write, before the commit.
        let account = "0123456789abcdef0123456789abcdef";
        db.execute(
            "INSERT INTO device_key VALUES(1,?,?,'pending')",
            params![account, &public(&a.seed)[..]],
        )
        .unwrap();
        m.insert(account, &a.seed[..]).unwrap();
        let b = load(&db, true, &with(&m)).unwrap();
        assert_eq!((b.store, *b.seed), (KEYCHAIN, *a.seed));
        assert_eq!(count(&db, "identity"), 0);
    }

    #[test]
    fn interrupted_first_start_without_rooms_starts_over() {
        let (db, m) = (db(), Mem::default());
        db.execute(
            "INSERT INTO device_key VALUES(1,'0123456789abcdef0123456789abcdef',?,'pending')",
            [&[7u8; 32][..]],
        )
        .unwrap();
        let a = load(&db, true, &with(&m)).unwrap();
        assert_eq!(a.store, KEYCHAIN);
        let b = load(&db, true, &with(&m)).unwrap();
        assert_eq!(*a.seed, *b.seed);
    }

    #[test]
    fn active_key_fails_closed_and_never_regenerates() {
        let (db, m) = (db(), Mem::default());
        load(&db, true, &with(&m)).unwrap();
        // Store unavailable, locked, item lost, and item replaced.
        let err = load(&db, true, &none).err().unwrap();
        assert!(err.downcast_ref::<DeviceKeyError>().is_some());
        *m.fail.lock().unwrap() = true;
        assert!(load(&db, true, &with(&m)).is_err());
        *m.fail.lock().unwrap() = false;
        let saved = m.items.lock().unwrap().clone();
        let account = saved.keys().next().unwrap().clone();
        m.items.lock().unwrap().insert(account.clone(), vec![9; 32]);
        assert!(load(&db, true, &with(&m)).is_err());
        m.items.lock().unwrap().clear();
        assert!(load(&db, true, &with(&m)).is_err());
        assert_eq!(count(&db, "identity"), 0);
        assert_eq!(count(&db, "device_key"), 1);
        // Putting the item back restores the same device.
        *m.items.lock().unwrap() = saved;
        assert_eq!(load(&db, true, &with(&m)).unwrap().store, KEYCHAIN);
    }

    #[test]
    fn seed_in_both_places_is_refused() {
        let (db, m) = (db(), Mem::default());
        load(&db, true, &with(&m)).unwrap();
        db.execute("INSERT INTO identity VALUES(1,?)", [&[1u8; 32][..]])
            .unwrap();
        assert!(load(&db, true, &with(&m)).is_err());
    }

    #[test]
    fn unfinished_key_with_rooms_fails_closed() {
        let (db, m) = (db(), Mem::default());
        db.execute(
            "INSERT INTO device_key VALUES(1,'0123456789abcdef0123456789abcdef',?,'pending')",
            [&[7u8; 32][..]],
        )
        .unwrap();
        db.execute("INSERT INTO rooms VALUES('r')", []).unwrap();
        assert!(load(&db, true, &with(&m)).is_err());
        assert!(load(&db, true, &none).is_err());
    }
}
