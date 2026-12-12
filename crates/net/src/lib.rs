//! Stateless admission boundary for direct, signed human messages only.
//! One complete QUIC stream = one core frame. No 0-RTT or forwarding.
//! Never obtain the session context or clock from the wire.
#![forbid(unsafe_code)]

pub mod ingress;

pub use pigeon_core::MAX_FRAME;
use pigeon_core::{Id, Key, Lease, Room, VerifiedEvent};
/// Cap the response stream before reading. One ACK v1: domain, version,
/// five IDs, epoch, two endpoint keys, two SHA-256 digests and signature.
pub const ACK_LEN: usize = 8 + 1 + 5 * 16 + 8 + 2 * 32 + 2 * 32 + 64;

pub const ALPN: &[u8] = b"pigeon/human/1";

/// Construct in trusted code after TLS. Bind exactly one local channel.
/// A different room/channel requires a fresh admission.
#[derive(Clone, Copy)]
pub struct Link {
    pub local: Key,
    pub remote: Key,
    pub room_id: Id,
    pub channel_id: Id,
}

/// A freshly read local roster snapshot. Return None on missing or stale
/// state, revocation, or if either side lacks access to this channel.
pub struct Roster<'a> {
    pub room: &'a Room,
    pub local_lease: &'a [u8],
    pub remote_lease: &'a [u8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Denied;

impl Link {
    fn members<'a>(
        &self,
        now: u64,
        lookup: impl FnOnce(&Self) -> Option<Roster<'a>>,
    ) -> Result<(&'a Room, Lease, Lease), Denied> {
        if self.local == self.remote || self.channel_id == [0; 16] {
            return Err(Denied);
        }
        let roster = lookup(self).ok_or(Denied)?;
        let room = roster.room;
        if room.room_id != self.room_id {
            return Err(Denied);
        }
        let local = room
            .verify_lease(roster.local_lease, self.local, now)
            .map_err(|_| Denied)?;
        let remote = room
            .verify_lease(roster.remote_lease, self.remote, now)
            .map_err(|_| Denied)?;
        if local.author_id == remote.author_id || local.signing_key == remote.signing_key {
            return Err(Denied);
        }
        Ok((room, local, remote))
    }

    /// Check before accepting a stream. This returns no reusable capability.
    pub fn admit<'a>(
        &self,
        now: u64,
        lookup: impl FnOnce(&Self) -> Option<Roster<'a>>,
    ) -> Result<(), Denied> {
        self.members(now, lookup).map(|_| ())
    }

    /// Enforce MAX_FRAME at the reader too, before allocating. Commit and
    /// deduplicate under the same roster generation before acknowledging.
    pub fn receive<'a>(
        &self,
        bytes: &[u8],
        now: u64,
        lookup: impl FnOnce(&Self) -> Option<Roster<'a>>,
    ) -> Result<VerifiedEvent, Denied> {
        if bytes.is_empty() || bytes.len() > MAX_FRAME {
            return Err(Denied);
        }
        let (room, _, remote) = self.members(now, lookup)?;
        let event = room
            .open(bytes, self.remote, self.channel_id, now)
            .map_err(|_| Denied)?;
        if event.lease() != &remote {
            return Err(Denied);
        }
        Ok(event)
    }

    /// Call only for a locally authored, durably queued frame immediately
    /// before writing. Drop the connection on revocation, even mid-write.
    pub fn outbound<'a>(
        &self,
        queued: &[u8],
        now: u64,
        lookup: impl FnOnce(&Self) -> Option<Roster<'a>>,
    ) -> Result<VerifiedEvent, Denied> {
        if queued.is_empty() || queued.len() > MAX_FRAME {
            return Err(Denied);
        }
        let (room, local, _) = self.members(now, lookup)?;
        let event = room
            .open(queued, self.local, self.channel_id, now)
            .map_err(|_| Denied)?;
        if event.lease() != &local {
            return Err(Denied);
        }
        Ok(event)
    }
}
