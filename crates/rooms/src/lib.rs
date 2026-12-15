//! Persistent authenticated group chat. Only an admitted host coordinates
//! delivery. All remote data travels over Iroh QUIC, never over daemon IPC.
#![forbid(unsafe_code)]
#![cfg(unix)]
mod db;
mod keys;
mod network;
use db::{Fallible, State};
pub use keys::DeviceKeyError;
use pigeon_room_wire::*;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
};

struct Service {
    home: PathBuf,
    state: Mutex<State>,
    network: AtomicBool,
    relay: AtomicU8,
}
impl Service {
    fn state(&self) -> Fallible<std::sync::MutexGuard<'_, State>> {
        self.state.lock().map_err(|_| "service unavailable".into())
    }
}
/// The error `request` returns when a joiner's link states a deadline that
/// has clearly passed. The host would decline it anyway.
pub const INVITE_EXPIRED: &str = "This invite has expired. Ask the room owner for a new link.";
/// The error `request` returns for an invite lifetime outside the bounds.
pub const INVALID_EXPIRY: &str = "Invite lifetime must be between 5 minutes and 7 days.";
static SERVICE: OnceLock<Arc<Service>> = OnceLock::new();
/// Error from `request` for a join whose invite came from a newer Pigeon.
pub const INVITE_NEEDS_UPDATE: &str =
    "This invite needs a newer Pigeon. Update Pigeon, then join again.";

/// What an "update available" hint needs: the newest Pigeon release an
/// authenticated room peer announced, only when it is ahead of this build.
/// `None` until room storage is open for this home.
pub fn update_hint(home: &Path) -> Option<Value> {
    let service = SERVICE.get().filter(|s| s.home == home)?;
    service.state().ok()?.update_hint()
}

/// Error returned by [`request`] when the device key is kept in the OS
/// secret store but cannot be read. Pigeon never makes a new identity then.
pub const DEVICE_KEY_ERROR: &str = "device_key_unavailable";

/// `PIGEON_KEYCHAIN=1` moves new and legacy seeds into the OS secret store.
/// It is opt-in until the platform gates in `docs/identity.md` pass. Turning
/// it off never hides a seed that already lives in the store.
fn adopt_keychain() -> bool {
    std::env::var_os("PIGEON_KEYCHAIN").is_some_and(|v| v == "1")
}
static START: Mutex<()> = Mutex::new(());

/// The daemon authenticates its owner and validates IPC operations *before*
/// this call. local_name and kind=pigeon are trusted internal data. A human
/// reply_to may come from the owner and is checked against stored events.
pub fn request(home: &Path, req: &Value) -> Result<Value, String> {
    let _guard = START.lock().map_err(|_| "Room service unavailable")?;
    let name = req["local_name"]
        .as_str()
        .filter(|n| valid_name(n))
        .unwrap_or("Pigeon");
    if SERVICE.get().is_none() {
        let state = State::open(home, name, adopt_keychain(), &pigeon_keychain::system).map_err(
            |e| match e.downcast_ref::<DeviceKeyError>() {
                Some(why) => {
                    eprintln!("pigeon: {why}");
                    DEVICE_KEY_ERROR.to_owned()
                }
                None => "Cannot open private room storage".to_owned(),
            },
        )?;
        eprintln!("pigeon: room signing key is in the {}", state.key_store);
        let _ = SERVICE.set(Arc::new(Service {
            home: home.into(),
            state: Mutex::new(state),
            network: false.into(),
            relay: 0.into(),
        }));
    }
    let service = SERVICE
        .get()
        .filter(|s| s.home == home)
        .ok_or("Room storage changed")?;
    let mut db = service.state().map_err(|_| "Room storage unavailable")?;
    let data = db
        .local(req, service.relay.load(Ordering::Relaxed))
        .map_err(|e| {
            // Channel refusals carry a stable code the daemon passes through.
            if let Some(refused) = e.downcast_ref::<db::Refused>() {
                return refused.0;
            }
            match req["op"].as_str() {
                Some("join") if e.to_string() == db::NEEDS_UPDATE => INVITE_NEEDS_UPDATE,
                _ if e.to_string() == INVITE_EXPIRED => INVITE_EXPIRED,
                _ if e.to_string() == INVALID_EXPIRY => INVALID_EXPIRY,
                Some("join") => {
                    "Invalid invite or already joined. Check your rooms or ask for a new link."
                }
                Some("send") => "Message refused. Check room membership, text, and recipient.",
                _ => "Room unavailable or action not permitted.",
            }
        })?;
    let needed = db
        .db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM rooms WHERE state IN ('open','pending','leaving'))",
            [],
            |r| r.get::<_, bool>(0),
        )
        .unwrap_or(false);
    drop(db);
    if needed && !service.network.swap(true, Ordering::AcqRel) {
        let worker = service.clone();
        if std::thread::Builder::new()
            .name("pigeon-rooms".into())
            .spawn(move || {
                if let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    rt.block_on(network::serve(worker.clone()));
                }
                worker.network.store(false, Ordering::Release);
            })
            .is_err()
        {
            service.network.store(false, Ordering::Release);
            return Err("Could not start room networking".into());
        }
    }
    Ok(data)
}
#[cfg(test)]
mod direct_tests;
#[cfg(test)]
mod guest_tests;
#[cfg(test)]
mod tests;
