//! The local daemon exposes an owner-only Unix socket. Its historical
//! in-process API remains confined to the existing snapshot consumers.
#![forbid(unsafe_code)]
#[cfg(unix)]
pub(crate) mod agent_board;
#[cfg(unix)]
pub(crate) mod asks;
#[cfg(unix)]
pub(crate) mod autonomy;
#[cfg(unix)]
pub mod autostart;
#[cfg(unix)]
pub(crate) mod board;
#[cfg(unix)]
pub mod ipc;
#[cfg(unix)]
pub(crate) mod memory;
#[cfg(unix)]
pub mod provider;
#[cfg(unix)]
pub(crate) mod team_board;
#[cfg(unix)]
pub mod update;
#[cfg(unix)]
pub(crate) mod usage;
#[cfg(unix)]
pub(crate) mod watch;
#[cfg(unix)]
pub mod web;
use pigeon_core::{Event, Lease, MAX_LEASE_SECONDS, Role, Room, SigningKey};
pub use pigeon_core::{Id, MAX_TEXT};
pub use pigeon_store::Message;
use pigeon_store::{Receipt, Store};
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Clock,
    Entropy,
    Rejected,
    Expired,
    Storage(pigeon_store::Error),
}
impl From<pigeon_store::Error> for Error {
    fn from(err: pigeon_store::Error) -> Self {
        Self::Storage(err)
    }
}
pub type Result<T> = std::result::Result<T, Error>;

fn now() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Clock)?
        .as_secs())
}
fn random_id() -> Result<Id> {
    let mut id = [0; 16];
    getrandom::fill(&mut id).map_err(|_| Error::Entropy)?;
    Ok(id)
}
fn signing_key() -> Result<SigningKey> {
    let mut seed = Zeroizing::new([0; 32]);
    getrandom::fill(seed.as_mut()).map_err(|_| Error::Entropy)?;
    Ok(SigningKey::from_bytes(&seed))
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[repr(u8)]
pub enum Channel {
    General = 1,
    Frontend = 2,
    Backend = 3,
    Integration = 4,
}
impl Channel {
    pub const ALL: [Self; 4] = [
        Self::General,
        Self::Frontend,
        Self::Backend,
        Self::Integration,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Frontend => "frontend",
            Self::Backend => "backend",
            Self::Integration => "integration",
        }
    }
    // Scoped to a room. Fixed IDs allow readback without a separate sidecar.
    fn id(self) -> Id {
        [self as u8; 16]
    }
}

pub struct LocalSession {
    store: Store,
    room: Room,
    author: SigningKey,
    device: SigningKey,
    lease: Vec<u8>,
    seq: u64,
}
impl LocalSession {
    /// Always creates a fresh local-only owner and room. Never resumes signing.
    pub fn start(dir: &Path) -> Result<Self> {
        let mut store = Store::open(dir)?;
        let time = now()?;
        store.purge_expired(time)?;
        let author = signing_key()?;
        let device = signing_key()?;
        let room = Room {
            room_id: random_id()?,
            owner_id: random_id()?,
            owner_key: author.verifying_key().to_bytes(),
            epoch: 1,
            expires_at: time.checked_add(MAX_LEASE_SECONDS).ok_or(Error::Clock)?,
        };
        let lease = room
            .issue(
                Lease {
                    room_id: room.room_id,
                    author_id: room.owner_id,
                    device: device.verifying_key().to_bytes(),
                    signing_key: room.owner_key,
                    role: Role::Owner,
                    epoch: 1,
                    issued_at: time,
                    expires_at: room.expires_at,
                },
                &author,
                time,
            )
            .map_err(|_| Error::Rejected)?;
        store.create_local_preview(room.room_id, room.expires_at, time)?;
        for channel in Channel::ALL {
            store.add_channel(room.room_id, channel.id(), channel.name(), time)?;
        }
        Ok(Self {
            store,
            room,
            author,
            device,
            lease,
            seq: 0,
        })
    }
    pub fn room_id(&self) -> Id {
        self.room.room_id
    }
    /// Call periodically even with no user interaction.
    pub fn tick(&mut self) -> Result<()> {
        let t = now()?;
        self.store.purge_expired(t)?;
        self.check(t)
    }
    fn check(&self, t: u64) -> Result<()> {
        if t >= self.room.expires_at {
            Err(Error::Expired)
        } else {
            Ok(())
        }
    }
    pub fn send(&mut self, channel: Channel, body: String) -> Result<Id> {
        let time = now()?;
        self.check(time)?;
        let seq = self.seq.checked_add(1).ok_or(Error::Rejected)?;
        let id = random_id()?;
        let event = Event {
            room_id: self.room.room_id,
            channel_id: channel.id(),
            author_id: self.room.owner_id,
            device: self.device.verifying_key().to_bytes(),
            event_id: id,
            author_seq: seq,
            lamport: seq,
            created_at: time,
            epoch: self.room.epoch,
            reply_to: None,
            body,
        };
        let signed = self
            .room
            .seal(&self.lease, &self.author, event, time)
            .map_err(|_| Error::Rejected)?;
        if self.store.persist(&signed, time)? != Receipt::Inserted {
            return Err(Error::Rejected);
        }
        self.seq = seq;
        Ok(id)
    }
    pub fn recent(&self, channel: Channel) -> Result<Vec<Message>> {
        let time = now()?;
        self.check(time)?;
        Ok(self.store.recent(self.room_id(), channel.id(), 50, time)?)
    }
    pub fn search(&self, channel: Channel, query: &str) -> Result<Vec<Message>> {
        let time = now()?;
        self.check(time)?;
        Ok(self
            .store
            .search(self.room_id(), channel.id(), query, 50, time)?)
    }
}
/// Remove only the confirmed, marked preview. Unlike history, this must not
/// run general expiry maintenance or create a database for a mistyped path.
pub fn forget_local(dir: &Path, room: Id, confirmation: Id) -> Result<()> {
    if room != confirmation || !dir.join("pigeon.sqlite").is_file() {
        return Err(Error::Rejected);
    }
    Store::open(dir)?.forget_local_preview(room, confirmation)?;
    Ok(())
}

/// Local owner explicitly selected one preview room and channel. Keep IDs,
/// signatures, paths, device details, and all other channels out of the pipe.
pub fn preview(dir: &Path, room: Id, channel: Channel) -> Result<(u64, Vec<String>)> {
    let mut store = Store::open(dir)?;
    let time = now()?;
    store.purge_expired(time)?;
    let (expires, rows) = store.local_snapshot(room, channel.id(), time)?;
    Ok((expires, rows.into_iter().map(|m| m.body).collect()))
}

/// Read-only view of the owner's local transcripts, not proof of authorship.
/// Opening the database also runs expiry maintenance.
pub fn history(dir: &Path, room: Id, channel: Channel) -> Result<Vec<Message>> {
    let mut store = Store::open(dir)?;
    let time = now()?;
    store.purge_expired(time)?;
    Ok(store.recent(room, channel.id(), 50, time)?)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn signed_local_lifecycle() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = LocalSession::start(&dir.path().join("state")).unwrap();
        let room = s.room_id();
        use Channel::*;
        assert_eq!(s.send(General, " ".into()), Err(Error::Rejected));
        assert_eq!(
            s.send(General, "x".repeat(MAX_TEXT + 1)),
            Err(Error::Rejected)
        );
        let id = s.send(General, "@pigeon inert text".into()).unwrap();
        s.send(Backend, "inert here too".into()).unwrap();
        assert_eq!(s.search(General, "inert").unwrap().len(), 1);
        assert_eq!(s.recent(General).unwrap()[0].lamport, 1);
        assert_eq!(s.recent(Frontend).unwrap().len(), 0);
        s.tick().unwrap();
        drop(s);
        assert_eq!(
            history(&dir.path().join("state"), room, General).unwrap()[0].event_id,
            id
        );
        let mut fresh = LocalSession::start(&dir.path().join("state")).unwrap();
        assert_ne!(fresh.room_id(), room);
        assert!(fresh.recent(General).unwrap().is_empty());
        fresh.room.expires_at = now().unwrap();
        assert_eq!(fresh.send(General, "late".into()), Err(Error::Expired));
    }
}
