//! Complete, bounded, owner-signed membership snapshots. A connection alone
//! is never authority. Only trusted owner actions may sign new snapshots.
use super::{sql, Entry, Error, Id, Result, Store};
use ed25519_dalek::{Signature, Signer, VerifyingKey};
use pigeon_core::{Key, Lease, Role, Room, SigningKey, LEASE_LEN, MAX_LEASE_SECONDS, VERSION};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

const PREFIX: &[u8; 8] = b"PGROST1\0";
const HEADER: usize = 8 + 1 + 16 + 16 + 32 + 4 * 8 + 1;
const MAX_MEMBERS: usize = 10;
const RECORD: usize = 32 + LEASE_LEN;
const SIGNATURE: usize = 64;
const MAX_COUNTER: u64 = i64::MAX as u64 - 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Member {
    pub member: Id,
    pub device: Key,
    pub signing: Key,
}

/// Public certificates only. No signing key or invitation is serialized.
/// Roster instances are immutable; commit with install_roster before sending.
#[derive(Clone)]
pub struct Roster {
    room: Room,
    revision: u64,
    issued: u64,
    deadline: u64,
    members: Vec<Member>,
    leases: Vec<Lease>,
    bytes: Vec<u8>,
}

impl Roster {
    /// Initialize on the owner device only. Never use a peer-supplied pin.
    pub fn new(room: Room, owner_device: Key, host: &SigningKey, now: u64) -> Result<Self> {
        let owner = Member {
            member: room.owner_id,
            device: owner_device,
            signing: room.owner_key,
        };
        Self::issue(room, 1, vec![owner], host, now, None)
    }

    pub fn room(&self) -> Room {
        self.room
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn members(&self) -> &[Member] {
        &self.members
    }

    pub fn lease(&self, member: Id) -> Option<&[u8]> {
        let i = self.members.iter().position(|m| m.member == member)?;
        let offset = HEADER + i * RECORD + 32;
        Some(&self.bytes[offset..offset + LEASE_LEN])
    }

    pub fn valid_until(&self) -> u64 {
        self.deadline
    }

    pub fn encode(&self) -> Vec<u8> {
        self.bytes.clone()
    }

    /// Only after an explicit owner approval, using the exact reviewed identity.
    pub fn admit(&self, member: Member, host: &SigningKey, now: u64) -> Result<Self> {
        self.active(now)?;
        if self.members.len() >= MAX_MEMBERS {
            return Err(Error::Capacity);
        }
        let mut members = self.members.clone();
        members.push(member);
        Self::issue(self.room, self.revision + 1, members, host, now, Some(self))
    }

    /// Revocation advances the epoch, invalidating all old certificates.
    /// The runtime must also close connections using the old epoch.
    pub fn revoke(&self, id: Id, host: &SigningKey, now: u64) -> Result<Self> {
        if id == self.room.owner_id || self.lease(id).is_none() || now < self.issued {
            return Err(Error::Invalid);
        }
        let mut members = self.members.clone();
        members.retain(|m| m.member != id);
        let mut room = self.room;
        room.epoch += 1;
        Self::issue(room, self.revision + 1, members, host, now, None)
    }

    /// Explicit owner action after a roster lease lapses, never room extension.
    pub fn renew(&self, host: &SigningKey, now: u64) -> Result<Self> {
        if now < self.deadline {
            return Err(Error::Invalid);
        }
        Self::issue(
            self.room,
            self.revision + 1,
            self.members.clone(),
            host,
            now,
            None,
        )
    }

    fn active(&self, now: u64) -> Result<()> {
        if self.issued > now || now >= self.deadline {
            return Err(Error::Unavailable);
        }
        Ok(())
    }

    fn issue(
        room: Room,
        revision: u64,
        mut members: Vec<Member>,
        host: &SigningKey,
        now: u64,
        previous: Option<&Self>,
    ) -> Result<Self> {
        if now >= room.expires_at
            || room.expires_at > MAX_COUNTER + 1
            || host.verifying_key().to_bytes() != room.owner_key
        {
            return Err(Error::Invalid);
        }
        members.sort_unstable_by_key(|m| m.member);
        let mut b = PREFIX.to_vec();
        b.push(VERSION);
        b.extend(room.room_id);
        b.extend(room.owner_id);
        b.extend(room.owner_key);
        for n in [room.expires_at, room.epoch, revision, now] {
            b.extend(n.to_be_bytes());
        }
        b.push(members.len() as u8);
        for m in members {
            b.extend(m.device);
            if let Some(lease) = previous.and_then(|p| p.lease(m.member)) {
                b.extend(lease);
                continue;
            }
            let lease = Lease {
                room_id: room.room_id,
                author_id: m.member,
                device: m.device,
                signing_key: m.signing,
                role: if m.member == room.owner_id {
                    Role::Owner
                } else {
                    Role::Member
                },
                epoch: room.epoch,
                issued_at: now,
                expires_at: room.expires_at.min(now + MAX_LEASE_SECONDS),
            };
            b.extend(room.issue(lease, host, now).map_err(|_| Error::Invalid)?);
        }
        b.extend(host.sign(&b).to_bytes());
        Self::decode(&b, room, now)
    }

    /// The owner, room ID and expiry must already be trusted. The supplied
    /// epoch is a *floor*, not evidence this is the latest owner revision.
    /// Obtain current state on reconnect, then ratchet with install_roster.
    pub fn decode(bytes: &[u8], pinned: Room, now: u64) -> Result<Self> {
        let r = Self::parse(bytes, pinned)?;
        r.active(now)?;
        Ok(r)
    }

    fn parse(bytes: &[u8], pinned: Room) -> Result<Self> {
        if bytes.len() < HEADER + RECORD + SIGNATURE
            || bytes.len() > HEADER + MAX_MEMBERS * RECORD + SIGNATURE
        {
            return Err(Error::Invalid);
        }
        let (body, signature) = bytes.split_at(bytes.len() - SIGNATURE);
        let mut read = Fields(body);
        if &read.array::<8>()? != PREFIX
            || read.array::<1>()? != [VERSION]
            || read.array::<16>()? != pinned.room_id
            || read.array::<16>()? != pinned.owner_id
            || read.array::<32>()? != pinned.owner_key
            || read.number()? != pinned.expires_at
        {
            return Err(Error::Invalid);
        }
        let epoch = read.number()?;
        let revision = read.number()?;
        let issued = read.number()?;
        let [n] = read.array::<1>()?;
        if epoch < pinned.epoch
            || !(1..=MAX_COUNTER).contains(&revision)
            || read.0.len() != n as usize * RECORD
        {
            return Err(Error::Invalid);
        }
        let key = VerifyingKey::from_bytes(&pinned.owner_key).map_err(|_| Error::Invalid)?;
        if key.is_weak() {
            return Err(Error::Invalid);
        }
        let sig = Signature::from_slice(signature).map_err(|_| Error::Invalid)?;
        key.verify_strict(body, &sig).map_err(|_| Error::Invalid)?;
        let room = Room { epoch, ..pinned };
        let mut members: Vec<Member> = Vec::with_capacity(n as usize);
        let mut deadline = room.expires_at;
        let mut leases = Vec::with_capacity(n as usize);
        for record in read.0.as_chunks::<RECORD>().0 {
            let (device, cert) = record.split_at(32);
            let device = device.try_into().map_err(|_| Error::Invalid)?;
            let lease = room
                .verify_lease(cert, device, issued)
                .map_err(|_| Error::Invalid)?;
            let m = Member {
                member: lease.author_id,
                device,
                signing: lease.signing_key,
            };
            if members.iter().any(|a| {
                a.member >= m.member
                    || [a.device, a.signing]
                        .iter()
                        .any(|k| *k == m.device || *k == m.signing)
            }) {
                return Err(Error::Conflict);
            }
            deadline = deadline.min(lease.expires_at);
            members.push(m);
            leases.push(lease);
        }
        if !members.iter().any(|m| m.member == room.owner_id) {
            return Err(Error::Invalid);
        }
        Ok(Self {
            room,
            revision,
            issued,
            deadline,
            members,
            leases,
            bytes: bytes.to_vec(),
        })
    }

    pub(super) fn authorize(&self, e: &Entry<'_>, peers: &[Id], now: u64) -> Result<()> {
        let m = self
            .members
            .iter()
            .find(|m| m.member == e.author)
            .ok_or(Error::Unavailable)?;
        let signed = self
            .room
            .open(e.wire, m.device, e.channel, now)
            .map_err(|_| Error::Unavailable)?;
        if !self.leases.contains(signed.lease())
            || peers.iter().any(|p| {
                *p == e.author
                    || !self
                        .leases
                        .iter()
                        .any(|l| l.author_id == *p && l.issued_at <= signed.event().created_at)
            })
        {
            return Err(Error::Unavailable);
        }
        Ok(())
    }
}

struct Fields<'a>(&'a [u8]);
impl Fields<'_> {
    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let (a, b) = self.0.split_at_checked(N).ok_or(Error::Invalid)?;
        self.0 = b;
        a.try_into().map_err(|_| Error::Invalid)
    }
    fn number(&mut self) -> Result<u64> {
        Ok(u64::from_be_bytes(self.array()?))
    }
}

fn load(db: &Connection, room: Id, now: u64) -> Result<Option<Roster>> {
    let (bytes, expires, owner_id, owner_key, epoch, clock) = db
        .query_row(
            "SELECT roster, expires, owner_id, owner_key, roster_epoch, roster_clock
        FROM rooms WHERE room=? AND expires>?",
            params![room, sql(now)?],
            |r| {
                Ok((
                    r.get::<_, Option<Vec<u8>>>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<Id>>(2)?,
                    r.get::<_, Option<Key>>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                ))
            },
        )
        .optional()?
        .ok_or(Error::Unavailable)?;
    match (bytes, owner_id, owner_key, epoch, clock) {
        (None, None, None, None, None) => Ok(None),
        (Some(b), Some(owner_id), Some(owner_key), Some(epoch), Some(clock))
            if sql(now)? >= clock =>
        {
            let epoch = u64::try_from(epoch).map_err(|_| Error::Unavailable)?;
            let clock = u64::try_from(clock).map_err(|_| Error::Unavailable)?;
            let r = Roster::parse(
                &b,
                Room {
                    room_id: room,
                    owner_id,
                    owner_key,
                    epoch,
                    expires_at: expires.try_into().map_err(|_| Error::Unavailable)?,
                },
            )?;
            if r.room.epoch != epoch || r.issued > clock {
                return Err(Error::Unavailable);
            }
            Ok(Some(r))
        }
        _ => Err(Error::Unavailable),
    }
}

/// Call under the same transaction as the operation being authorized.
pub(crate) fn load_active(db: &Connection, room: Id, now: u64) -> Result<Option<Roster>> {
    let roster = load(db, room, now)?;
    if let Some(r) = &roster {
        r.active(now)?;
    }
    Ok(roster)
}

pub(crate) fn observe(db: &Connection, room: Id, now: u64) -> Result<()> {
    db.execute(
        "UPDATE rooms SET roster_clock=?1 WHERE room=?2 AND roster_clock<?1",
        params![sql(now)?, room],
    )?;
    Ok(())
}

impl Store {
    /// Owner guard only: after explicit review and authentication, consume
    /// the invitation signature and commit the new certificate in one write.
    /// Persist only the signature tail as the room-scoped replay marker.
    /// Never supply an invitation secret or a peer-proposed receipt as tag.
    pub fn admit_once(
        &mut self,
        expected: &Roster,
        member: Member,
        host: &SigningKey,
        now: u64,
        invite_tag: &[u8; 64],
    ) -> Result<Roster> {
        let room = expected.room.room_id;
        let next = expected.admit(member, host, now)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let current = load_active(&tx, room, now)?.ok_or(Error::Unavailable)?;
        if current.bytes != expected.bytes {
            return Err(Error::Conflict);
        }
        if tx.execute(
            "INSERT INTO redeemed_invites(room,tag) VALUES(?,?) ON CONFLICT DO NOTHING",
            params![room, &invite_tag[32..]],
        )? != 1
        {
            return Err(Error::Conflict);
        }
        tx.execute(
            "UPDATE rooms SET roster=?,roster_clock=? WHERE room=?",
            params![&next.bytes, sql(now)?, room],
        )?;
        tx.commit()?;
        Ok(next)
    }

    /// Pin on first install from independently verified admission state only.
    /// Higher signed revisions may skip intervening snapshots on reconnect.
    /// An epoch change drops old deliveries, not already-delivered history.
    pub fn install_roster(&mut self, roster: &Roster, now: u64) -> Result<()> {
        roster.active(now)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let room = roster.room;
        let old = load(&tx, room.room_id, now)?;
        if let Some(old) = old {
            if old.room.owner_key != room.owner_key
                || old.room.owner_id != room.owner_id
                || old.room.expires_at != room.expires_at
                || old.room.epoch > room.epoch
                || old.issued > roster.issued
                || old.revision > roster.revision
                || (old.revision == roster.revision && old.bytes != roster.bytes)
                || old.members.iter().any(|m| {
                    (m.member == room.owner_id || old.room.epoch == room.epoch)
                        && !roster.members.contains(m)
                })
            {
                return Err(Error::Conflict);
            }
            let changed = old
                .members
                .iter()
                .any(|m| old.lease(m.member) != roster.lease(m.member));
            if old.room.epoch != room.epoch || changed {
                // No re-signing or silent re-targeting after revocation or renewal.
                tx.execute("DELETE FROM deliveries WHERE room=?", [room.room_id])?;
            }
        } else if !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM rooms WHERE room=?1 AND expires=?2 AND n=0
                AND NOT EXISTS(SELECT 1 FROM local_previews WHERE room=?1))",
            params![room.room_id, sql(room.expires_at)?],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(Error::Conflict);
        }
        tx.execute("UPDATE rooms SET roster=?1,owner_id=?2,owner_key=?3,roster_epoch=?4,roster_clock=?5 WHERE room=?6",
            params![&roster.bytes,room.owner_id,room.owner_key,sql(room.epoch)?,sql(now)?,room.room_id])?;
        tx.commit()?;
        Ok(())
    }

    /// Returns active state only, not proof of online freshness. Recheck on use.
    pub fn roster(&self, room: Id, now: u64) -> Result<Roster> {
        load_active(&self.0, room, now)?.ok_or(Error::Unavailable)
    }

    /// Owner-only recovery for explicit lease renewal. Does not activate
    /// expired certificates or resurrect an expired room.
    pub fn owner_roster(&self, room: Id, host: &SigningKey, now: u64) -> Result<Roster> {
        let r = load(&self.0, room, now)?.ok_or(Error::Unavailable)?;
        if host.verifying_key().to_bytes() != r.room.owner_key {
            return Err(Error::Unavailable);
        }
        Ok(r)
    }
}

/// Explicit rolling policy for active two-device chat only. Generic room
/// expiry and install_roster remain immutable. No new invite or admission.
pub const PAIR_WINDOW: u64 = 1800;
impl Roster {
    pub fn roll_pair(&self, host: &SigningKey, now: u64) -> Result<Self> {
        self.active(now)?;
        if self.members.len() != 2 || self.deadline - now > PAIR_WINDOW / 2 {
            return Err(Error::Invalid);
        }
        let mut room = self.room;
        room.expires_at = now.checked_add(PAIR_WINDOW).ok_or(Error::Invalid)?;
        Self::issue(
            room,
            self.revision.checked_add(1).ok_or(Error::Invalid)?,
            self.members.clone(),
            host,
            now,
            None,
        )
    }
}
impl Store {
    /// An untrusted caller cannot extend a deadline with an unsigned time:
    /// the complete next roster must be owner-signed, contiguous, fresh and
    /// bind exactly the current pair. Never invalidate unacknowledged wires.
    pub fn advance_pair(&mut self, next: &Roster, now: u64) -> Result<()> {
        next.active(now)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let room = next.room;
        let old = load_active(&tx, room.room_id, now)?.ok_or(Error::Unavailable)?;
        if old.members.len() != 2
            || old.members != next.members
            || old.room.owner_id != room.owner_id
            || old.room.owner_key != room.owner_key
            || old.room.epoch != room.epoch
            || old.revision.checked_add(1) != Some(next.revision)
            || next.issued < old.issued
            || next.issued >= old.deadline
            || old.deadline - next.issued > PAIR_WINDOW / 2
            || next.issued.checked_add(PAIR_WINDOW) != Some(room.expires_at)
            || next.deadline != room.expires_at
            || room.expires_at <= old.room.expires_at
            || tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM deliveries WHERE room=?)",
                [room.room_id],
                |row| row.get::<_, bool>(0),
            )?
        {
            return Err(Error::Conflict);
        }
        tx.execute(
            "UPDATE rooms SET expires=?,roster=?,roster_clock=? WHERE room=?",
            params![sql(room.expires_at)?, &next.bytes, sql(now)?, room.room_id],
        )?;
        tx.commit()?;
        Ok(())
    }
}
