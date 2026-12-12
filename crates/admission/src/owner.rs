use super::{Applicant, Error, Guard, Id, Invite, Key, Result, Review, Room, SigningKey};
use pigeon_store::{Member, Roster, Store};

/// One owner-controlled review session. Reopen after changing the roster
/// elsewhere. Outstanding invites are local to the session and intentionally
/// cannot be redeemed after restart. Already admitted members survive restart.
///
/// A successful approval commits the new roster and a spent marker together.
/// Neither the invite nor its secret is written to the store. Never route these
/// methods to a remote caller: only an explicit local decision grants entry.
pub struct OwnerAdmission<'a> {
    store: &'a mut Store,
    host: &'a SigningKey,
    roster: Roster,
    guard: Guard,
}

impl<'a> OwnerAdmission<'a> {
    /// Use a locally trusted room pin and the owner's actual transport key.
    /// The database must already contain the current, active owner roster.
    pub fn open(
        store: &'a mut Store,
        pinned: Room,
        endpoint: Key,
        host: &'a SigningKey,
        now: u64,
    ) -> Result<Self> {
        if host.verifying_key().to_bytes() != pinned.owner_key {
            return Err(Error::Invalid);
        }
        let roster = store
            .roster(pinned.room_id, now)
            .map_err(|_| Error::Unavailable)?;
        let room = roster.room();
        if room.owner_id != pinned.owner_id
            || room.owner_key != pinned.owner_key
            || room.expires_at != pinned.expires_at
            || room.epoch < pinned.epoch
            || !roster
                .members()
                .iter()
                .any(|m| m.member == room.owner_id && m.device == endpoint)
        {
            return Err(Error::Invalid);
        }
        let mut guard = Guard::new(room, endpoint)?;
        guard.clock = now;
        guard.roster = roster
            .members()
            .iter()
            .map(|m| Applicant {
                member: m.member,
                device: m.device,
                signing: m.signing,
            })
            .collect();
        Ok(Self {
            store,
            host,
            roster,
            guard,
        })
    }

    /// A pending invite cannot outlive this session's membership lease.
    pub fn mint(&mut self, now: u64, expires: u64) -> Result<Invite> {
        if expires > self.roster.valid_until() {
            return Err(Error::Stale);
        }
        self.guard.mint(self.host, now, expires)
    }

    /// `peer` is the endpoint reported by the authenticated transport.
    /// An application must separately bound queued UI reviews and connections.
    pub fn review(
        &mut self,
        invite: &Invite,
        peer: Key,
        member: Id,
        signing: Key,
        proof: [u8; 64],
        now: u64,
    ) -> Result<Review> {
        self.guard.review(invite, peer, member, signing, proof, now)
    }

    /// Declining this candidate invalidates all pending uses of that invite.
    pub fn decline(&mut self, review: Review, now: u64) -> Result<()> {
        self.guard.decline(review, now)
    }

    /// Approve exactly the applicant displayed by the local review UI.
    /// Burn the pending handle before attempting the compare-and-swap. On a
    /// storage failure the owner must check the latest roster and mint again;
    /// never release an uncommitted certificate or retry an ambiguous outcome.
    pub fn approve(&mut self, review: Review, now: u64) -> Result<Roster> {
        self.guard.tick(now)?;
        self.guard
            .pending
            .remove(&review.tag)
            .ok_or(Error::Unavailable)?;
        let a = review.applicant;
        self.guard.check(a)?;
        let member = Member {
            member: a.member,
            device: a.device,
            signing: a.signing,
        };
        let committed = self
            .store
            .admit_once(&self.roster, member, self.host, now, &review.tag)
            .map_err(|_| Error::Unavailable)?;
        self.guard.roster.push(a);
        self.roster = committed.clone();
        Ok(committed)
    }
}
