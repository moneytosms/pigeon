//! Owner-side invitation code, not a network service. Use [`OwnerAdmission`]
//! to commit admission against an existing signed roster. [`Guard`] by itself
//! is only an offline fixture. Outstanding invitations die with their guard;
//! no invitation secret or private signing key is recovered from the database.
//! Use trusted Unix seconds and independently verified full host keys.
#![forbid(unsafe_code)]
mod owner;
use base64ct::{Base64UrlUnpadded as B64, Encoding};
use ed25519_dalek::{Signature, Signer, VerifyingKey};
pub use owner::OwnerAdmission;
use pigeon_core::{Id, Key, Lease, Role, Room, SigningKey, MAX_LEASE_SECONDS, VERSION};
use std::{collections::HashMap, fmt};
use zeroize::Zeroizing;

const PREFIX: &[u8; 8] = b"PGJOIN1\0";
const BODY: usize = 9 + 16 + 16 + 32 + 32 + 8 * 3 + 32;
const LEN: usize = BODY + 64;
const MAX_INVITES: usize = 256;
const MAX_MEMBERS: usize = 10;
const MAX_INVITE_SECONDS: u64 = 7 * 24 * 60 * 60;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Stale,
    Unavailable,
    Collision,
    Capacity,
    Entropy,
}
type Result<T> = std::result::Result<T, Error>;

fn key(raw: Key) -> Result<VerifyingKey> {
    let k = VerifyingKey::from_bytes(&raw).map_err(|_| Error::Invalid)?;
    if k.is_weak() {
        return Err(Error::Invalid);
    }
    Ok(k)
}

pub struct Invite(Zeroizing<[u8; LEN]>);
impl fmt::Display for Invite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted invitation]")
    }
}
impl fmt::Debug for Invite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl Invite {
    /// Sensitive copy/paste only. Never log or place the returned text in a URL.
    pub fn expose(&self) -> Zeroizing<String> {
        Zeroizing::new(B64::encode_string(&self.0[..]))
    }
    /// Decoding does not establish trust. Call preview before connecting.
    pub fn decode(text: &str) -> Result<Self> {
        if text.len() != (LEN * 8).div_ceil(6) {
            return Err(Error::Invalid);
        }
        let mut buf = Zeroizing::new([0; LEN]);
        if B64::decode(text, &mut buf[..])
            .map_err(|_| Error::Invalid)?
            .len()
            != LEN
        {
            return Err(Error::Invalid);
        }
        Ok(Self(buf))
    }
    fn tag(&self) -> [u8; 64] {
        self.0[BODY..].try_into().expect("fixed signature")
    }
    /// Returns authenticated room ID and endpoint. Never derive the pin from
    /// the invitation being verified. Room display metadata is not in v1.
    pub fn preview(&self, pinned_owner: Key, now: u64) -> Result<(Id, Key)> {
        let b = &self.0[..];
        if &b[..8] != PREFIX || b[8] != VERSION || b[41..73] != pinned_owner {
            return Err(Error::Invalid);
        }
        key(pinned_owner)?
            .verify_strict(&b[..BODY], &Signature::from_bytes(&self.tag()))
            .map_err(|_| Error::Invalid)?;
        let epoch = u64::from_be_bytes(b[105..113].try_into().unwrap());
        if b[9..25] == [0; 16] || b[25..41] == [0; 16] || !(1..i64::MAX as u64).contains(&epoch) {
            return Err(Error::Invalid);
        }
        let issued = u64::from_be_bytes(b[113..121].try_into().unwrap());
        let expires = u64::from_be_bytes(b[121..129].try_into().unwrap());
        if now < issued
            || now >= expires
            || expires > i64::MAX as u64
            || expires - issued > MAX_INVITE_SECONDS
        {
            return Err(Error::Stale);
        }
        let endpoint = b[73..105].try_into().unwrap();
        key(endpoint)?;
        Ok((b[9..25].try_into().unwrap(), endpoint))
    }
    /// Applicant proof binds their signing identity to the authenticated
    /// transport, proposed member ID and this exact invitation.
    pub fn proof(&self, member: Id, device: Key, signer: &SigningKey) -> [u8; 64] {
        signer.sign(&self.challenge(member, device)).to_bytes()
    }
    fn challenge(&self, member: Id, device: Key) -> Vec<u8> {
        [b"PGCLAIM1".as_slice(), &self.tag(), &member, &device].concat()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Applicant {
    pub member: Id,
    pub device: Key,
    pub signing: Key,
}
/// Local UI review handle only. Do not serialize or expose to peer.
pub struct Review {
    tag: [u8; 64],
    applicant: Applicant,
}
impl Review {
    pub fn applicant(&self) -> Applicant {
        self.applicant
    }
}

pub struct Guard {
    room: Room,
    endpoint: Key,
    pending: HashMap<[u8; 64], u64>,
    roster: Vec<Applicant>,
    clock: u64,
}
impl Guard {
    pub fn new(room: Room, endpoint: Key) -> Result<Self> {
        key(endpoint)?;
        key(room.owner_key)?;
        if room.room_id == [0; 16]
            || room.owner_id == [0; 16]
            || room.epoch == 0
            || room.epoch >= i64::MAX as u64
            || room.expires_at > i64::MAX as u64
        {
            return Err(Error::Invalid);
        }
        Ok(Self {
            room,
            endpoint,
            pending: HashMap::new(),
            roster: vec![Applicant {
                member: room.owner_id,
                device: endpoint,
                signing: room.owner_key,
            }],
            clock: 0,
        })
    }
    fn tick(&mut self, now: u64) -> Result<()> {
        if now < self.clock {
            return Err(Error::Stale);
        }
        self.clock = now;
        self.pending.retain(|_, end| now < *end);
        if now >= self.room.expires_at {
            return Err(Error::Stale);
        }
        Ok(())
    }
    pub fn mint(&mut self, host: &SigningKey, now: u64, expires: u64) -> Result<Invite> {
        self.tick(now)?;
        if host.verifying_key().to_bytes() != self.room.owner_key {
            return Err(Error::Invalid);
        }
        if expires <= now || expires > self.room.expires_at || expires - now > MAX_INVITE_SECONDS {
            return Err(Error::Stale);
        }
        if self.pending.len() >= MAX_INVITES || self.roster.len() >= MAX_MEMBERS {
            return Err(Error::Capacity);
        }
        let mut buf = Zeroizing::new([0; LEN]);
        buf[..8].copy_from_slice(PREFIX);
        buf[8] = VERSION;
        buf[9..25].copy_from_slice(&self.room.room_id);
        buf[25..41].copy_from_slice(&self.room.owner_id);
        buf[41..73].copy_from_slice(&self.room.owner_key);
        buf[73..105].copy_from_slice(&self.endpoint);
        buf[105..113].copy_from_slice(&self.room.epoch.to_be_bytes());
        buf[113..121].copy_from_slice(&now.to_be_bytes());
        buf[121..129].copy_from_slice(&expires.to_be_bytes());
        getrandom::fill(&mut buf[129..BODY]).map_err(|_| Error::Entropy)?;
        let tag = host.sign(&buf[..BODY]).to_bytes();
        if self.pending.insert(tag, expires).is_some() {
            return Err(Error::Collision);
        }
        buf[BODY..].copy_from_slice(&tag);
        Ok(Invite(buf))
    }
    /// peer MUST come from authenticated transport, never request data.
    pub fn review(
        &mut self,
        invite: &Invite,
        peer: Key,
        member: Id,
        signing: Key,
        proof: [u8; 64],
        now: u64,
    ) -> Result<Review> {
        self.tick(now)?;
        // Unknown and already spent tags do not incur signature checks.
        if !self.pending.contains_key(&invite.tag())
            || invite.preview(self.room.owner_key, now)? != (self.room.room_id, self.endpoint)
        {
            return Err(Error::Unavailable);
        }
        key(peer)?;
        key(signing)?
            .verify_strict(
                &invite.challenge(member, peer),
                &Signature::from_bytes(&proof),
            )
            .map_err(|_| Error::Invalid)?;
        let applicant = Applicant {
            member,
            device: peer,
            signing,
        };
        self.check(applicant)?;
        Ok(Review {
            tag: invite.tag(),
            applicant,
        })
    }
    fn check(&self, a: Applicant) -> Result<()> {
        if a.member == [0; 16]
            || self.roster.iter().any(|r| {
                a.member == r.member
                    || [r.device, r.signing]
                        .iter()
                        .any(|k| *k == a.device || *k == a.signing)
            })
        {
            return Err(Error::Collision);
        }
        if self.roster.len() >= MAX_MEMBERS {
            return Err(Error::Capacity);
        }
        Ok(())
    }
    /// Explicit owner decline burns this invitation and all concurrent review
    /// handles for it. Dropping the review instead leaves the invitation usable.
    pub fn decline(&mut self, review: Review, now: u64) -> Result<()> {
        self.tick(now)?;
        self.pending.remove(&review.tag).ok_or(Error::Unavailable)?;
        Ok(())
    }

    /// Invoke only on explicit local owner confirmation of this exact review.
    /// Dropping a review grants nothing. Recheck stale/concurrent decisions.
    pub fn approve(&mut self, review: Review, host: &SigningKey, now: u64) -> Result<Vec<u8>> {
        self.tick(now)?;
        if !self.pending.contains_key(&review.tag) {
            return Err(Error::Unavailable);
        }
        let a = review.applicant;
        self.check(a)?;
        let lease = self
            .room
            .issue(
                Lease {
                    room_id: self.room.room_id,
                    author_id: a.member,
                    device: a.device,
                    signing_key: a.signing,
                    role: Role::Member,
                    epoch: self.room.epoch,
                    issued_at: now,
                    expires_at: self.room.expires_at.min(now + MAX_LEASE_SECONDS),
                },
                host,
                now,
            )
            .map_err(|_| Error::Invalid)?;
        self.pending.remove(&review.tag);
        self.roster.push(a);
        Ok(lease)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sk(n: u8) -> SigningKey {
        SigningKey::from_bytes(&[n; 32])
    }
    fn pk(n: u8) -> Key {
        sk(n).verifying_key().to_bytes()
    }
    fn room() -> Room {
        Room {
            room_id: [4; 16],
            owner_id: [1; 16],
            owner_key: pk(1),
            epoch: 2,
            expires_at: 5000,
        }
    }
    fn setup() -> (Guard, Invite) {
        let mut g = Guard::new(room(), pk(2)).unwrap();
        let i = g.mint(&sk(1), 10, 80).unwrap();
        (g, i)
    }
    fn claim(g: &mut Guard, i: &Invite, n: u8) -> Review {
        g.review(
            i,
            pk(n),
            [n; 16],
            pk(n + 1),
            i.proof([n; 16], pk(n), &sk(n + 1)),
            11,
        )
        .unwrap()
    }
    #[test]
    fn copy_pin_tamper_expiry() {
        let (_, i) = setup();
        let text = i.expose();
        assert_eq!(
            format!("{i:?} {i}"),
            "[redacted invitation] [redacted invitation]"
        );
        assert!(Invite::decode(&text[1..]).is_err());
        let mut j = Invite::decode(&text).unwrap();
        assert_eq!(j.preview(pk(1), 10), Ok(([4; 16], pk(2))));
        assert!(j.preview(pk(3), 10).is_err());
        assert!(j.preview(pk(1), 9).is_err());
        assert!(j.preview(pk(1), 80).is_err());
        for index in [8, 10, 75, 105, 129, BODY, LEN - 1] {
            j.0[index] ^= 1;
            assert!(j.preview(pk(1), 11).is_err());
            j.0[index] ^= 1;
        }
    }
    #[test]
    fn decline_invalidates_all_competing_reviews_but_not_other_invites() {
        let (mut g, i) = setup();
        let other = g.mint(&sk(1), 10, 80).unwrap();
        let a = claim(&mut g, &i, 5);
        let b = claim(&mut g, &i, 7);
        let c = claim(&mut g, &other, 9);
        g.decline(a, 12).unwrap();
        assert_eq!(g.approve(b, &sk(1), 12), Err(Error::Unavailable));
        assert!(g
            .review(
                &i,
                pk(5),
                [5; 16],
                pk(6),
                i.proof([5; 16], pk(5), &sk(6)),
                12
            )
            .is_err());
        assert!(g.approve(c, &sk(1), 12).is_ok());
    }

    #[test]
    fn bounded_lifetime_and_clock() {
        let mut g = Guard::new(
            Room {
                expires_at: i64::MAX as u64,
                ..room()
            },
            pk(2),
        )
        .unwrap();
        assert!(matches!(
            g.mint(&sk(1), 2, 3 + MAX_INVITE_SECONDS),
            Err(Error::Stale)
        ));
        let last = g.mint(&sk(1), 2, 2 + MAX_INVITE_SECONDS).unwrap();
        assert!(last.preview(pk(1), 1 + MAX_INVITE_SECONDS).is_ok());
        assert!(last.preview(pk(1), 2 + MAX_INVITE_SECONDS).is_err());
        assert!(matches!(g.mint(&sk(1), 1, 4), Err(Error::Stale)));
        assert!(matches!(
            g.mint(&sk(1), i64::MAX as u64, u64::MAX),
            Err(Error::Stale)
        ));
    }

    #[test]
    fn first_approval_wins() {
        let (mut g, i) = setup();
        let a = claim(&mut g, &i, 5);
        let b = claim(&mut g, &i, 7);
        assert_eq!(g.roster.len(), 1);
        let cert = g.approve(a, &sk(1), 12).unwrap();
        let l = room().verify_lease(&cert, pk(5), 12).unwrap();
        assert_eq!(
            (l.author_id, l.role, l.signing_key, l.expires_at),
            ([5; 16], Role::Member, pk(6), 3612)
        );
        assert_eq!(g.approve(b, &sk(1), 12), Err(Error::Unavailable));
    }
    #[test]
    fn collision_after_review() {
        let (mut g, i) = setup();
        let j = g.mint(&sk(1), 10, 80).unwrap();
        let a = claim(&mut g, &i, 5);
        let b = claim(&mut g, &j, 5);
        g.approve(a, &sk(1), 12).unwrap();
        assert_eq!(g.approve(b, &sk(1), 12), Err(Error::Collision));
        for (member, device, signing) in [(5, 8, 9), (8, 6, 9), (8, 9, 2), (1, 8, 9)] {
            assert!(matches!(
                g.review(
                    &j,
                    pk(device),
                    [member; 16],
                    pk(signing),
                    j.proof([member; 16], pk(device), &sk(signing)),
                    13
                ),
                Err(Error::Collision)
            ));
        }
    }
    #[test]
    fn wrong_peer_host_and_expired_review() {
        let (mut g, i) = setup();
        let proof = i.proof([5; 16], pk(5), &sk(6));
        assert!(g.review(&i, pk(7), [5; 16], pk(6), proof, 11).is_err());
        let a = claim(&mut g, &i, 5);
        let b = claim(&mut g, &i, 5);
        assert!(g.approve(a, &sk(2), 12).is_err());
        assert!(g.approve(b, &sk(1), 80).is_err());
        assert!(g.review(&i, pk(5), [5; 16], pk(6), proof, 11).is_err());
        let mut fresh = Guard::new(room(), pk(2)).unwrap();
        assert!(fresh.review(&i, pk(5), [5; 16], pk(6), proof, 11).is_err());
    }
}
