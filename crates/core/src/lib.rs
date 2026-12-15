//! Protocol v1: direct authenticated human messages, not forwarded history.
//! The daemon supplies trusted state, not the peer. No payload is executable.
#![forbid(unsafe_code)]

pub mod search;

pub use ed25519_dalek::SigningKey;
use ed25519_dalek::{Signature, Signer, VerifyingKey};

pub type Id = [u8; 16];
pub type Key = [u8; 32];
pub const VERSION: u8 = 1;
pub const MAX_TEXT: usize = 32 * 1024;
pub const MAX_LEASE_SECONDS: u64 = 3600;
const LEASE: &[u8; 8] = b"PGLEASE\0";
const MESSAGE: &[u8; 8] = b"PGHUMAN\0";
pub const LEASE_LEN: usize = 8 + 1 + 16 * 2 + 32 * 2 + 1 + 8 * 3 + 64;
pub const MAX_FRAME: usize = 8 + 1 + LEASE_LEN + 2 + 16 * 2 + 8 * 3 + 1 + 16 + 4 + MAX_TEXT + 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Malformed,
    Version,
    Size,
    Signature,
    Scope,
    Identity,
    Stale,
    Counter,
    Body,
    Unsupported,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "pigeon protocol: {self:?}")
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Role {
    Owner = 1,
    Member = 2,
}

/// Pinned locally at admission; update epoch only from trusted host state.
#[derive(Clone, Copy)]
pub struct Room {
    pub room_id: Id,
    pub owner_id: Id,
    pub owner_key: Key,
    pub epoch: u64,
    pub expires_at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lease {
    pub room_id: Id,
    pub author_id: Id,
    pub device: Key,
    pub signing_key: Key,
    pub role: Role,
    pub epoch: u64,
    pub issued_at: u64,
    pub expires_at: u64,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Event {
    pub room_id: Id,
    pub channel_id: Id,
    pub author_id: Id,
    pub device: Key,
    pub event_id: Id,
    pub author_seq: u64,
    pub lamport: u64,
    pub created_at: u64,
    pub epoch: u64,
    pub reply_to: Option<Id>,
    pub body: String,
}
impl Event {
    pub fn order_key(&self) -> (u64, Id, Id) {
        (self.lamport, self.author_id, self.event_id)
    }
}

/// Only constructible by checking the exact signed bytes. Not a permanent
/// capability: reverify against current state before subsequent admission.
pub struct VerifiedEvent {
    event: Event,
    lease: Lease,
    frame: Vec<u8>,
}
impl VerifiedEvent {
    pub fn event(&self) -> &Event {
        &self.event
    }
    pub fn lease(&self) -> &Lease {
        &self.lease
    }
    pub fn encode(&self) -> Vec<u8> {
        self.frame.clone()
    }
}

fn key(bytes: &Key) -> Result<VerifyingKey, Error> {
    let k = VerifyingKey::from_bytes(bytes).map_err(|_| Error::Identity)?;
    if k.is_weak() {
        return Err(Error::Identity);
    }
    Ok(k)
}
fn verify_signature(k: &Key, frame: &[u8]) -> Result<(), Error> {
    let n = frame.len().checked_sub(64).ok_or(Error::Malformed)?;
    let sig = Signature::from_slice(&frame[n..]).map_err(|_| Error::Malformed)?;
    key(k)?
        .verify_strict(&frame[..n], &sig)
        .map_err(|_| Error::Signature)
}
fn sign(mut bytes: Vec<u8>, k: &SigningKey) -> Vec<u8> {
    let sig = k.sign(&bytes);
    bytes.extend(sig.to_bytes());
    bytes
}
fn counter(n: u64) -> bool {
    n > 0 && n < i64::MAX as u64
}

impl Room {
    fn check(&self, l: &Lease, device: Key, now: u64) -> Result<(), Error> {
        if l.room_id != self.room_id || self.room_id == [0; 16] || self.owner_id == [0; 16] {
            return Err(Error::Scope);
        }
        if l.epoch != self.epoch
            || !counter(l.epoch)
            || l.issued_at > now
            || now >= l.expires_at
            || l.expires_at > self.expires_at
            || self.expires_at > i64::MAX as u64
            || l.expires_at - l.issued_at > MAX_LEASE_SECONDS
        {
            return Err(Error::Stale);
        }
        let owner = l.role == Role::Owner;
        if l.author_id == [0; 16]
            || l.device != device
            || owner != (l.author_id == self.owner_id)
            || owner != (l.signing_key == self.owner_key)
        {
            return Err(Error::Identity);
        }
        key(&l.device)?;
        key(&l.signing_key)?;
        Ok(())
    }

    /// Host only. Admission policy and one-device-per-member roster live
    /// outside the codec. All timestamps are Unix seconds, expiry exclusive.
    pub fn issue(&self, l: Lease, host: &SigningKey, now: u64) -> Result<Vec<u8>, Error> {
        if host.verifying_key().to_bytes() != self.owner_key {
            return Err(Error::Identity);
        }
        self.check(&l, l.device, now)?;
        let mut b = LEASE.to_vec();
        b.push(VERSION);
        b.extend(l.room_id);
        b.extend(l.author_id);
        b.extend(l.device);
        b.extend(l.signing_key);
        b.push(l.role as u8);
        for n in [l.epoch, l.issued_at, l.expires_at] {
            b.extend(n.to_be_bytes());
        }
        Ok(sign(b, host))
    }

    pub fn verify_lease(&self, bytes: &[u8], peer: Key, now: u64) -> Result<Lease, Error> {
        if bytes.len() != LEASE_LEN {
            return Err(Error::Size);
        }
        let mut r = Reader(bytes);
        r.header(LEASE)?;
        verify_signature(&self.owner_key, bytes)?;
        let lease = Lease {
            room_id: r.array()?,
            author_id: r.array()?,
            device: r.array()?,
            signing_key: r.array()?,
            role: match r.byte()? {
                1 => Role::Owner,
                2 => Role::Member,
                _ => return Err(Error::Unsupported),
            },
            epoch: r.number()?,
            issued_at: r.number()?,
            expires_at: r.number()?,
        };
        self.check(&lease, peer, now)?;
        Ok(lease)
    }

    /// Construct a local signed frame. Send only after durable queueing.
    pub fn seal(
        &self,
        lease: &[u8],
        author: &SigningKey,
        e: Event,
        now: u64,
    ) -> Result<VerifiedEvent, Error> {
        let l = self.verify_lease(lease, e.device, now)?;
        if l.author_id != e.author_id || l.signing_key != author.verifying_key().to_bytes() {
            return Err(Error::Identity);
        }
        if e.room_id != l.room_id || e.epoch != l.epoch {
            return Err(Error::Scope);
        }
        validate(&e, &l, now)?;
        let mut b = MESSAGE.to_vec();
        b.push(VERSION);
        b.extend(lease);
        b.extend([1, 1]); // origin human, kind plain text
        b.extend(e.channel_id);
        b.extend(e.event_id);
        for n in [e.author_seq, e.lamport, e.created_at] {
            b.extend(n.to_be_bytes());
        }
        b.push(u8::from(e.reply_to.is_some()));
        if let Some(id) = e.reply_to {
            b.extend(id);
        }
        b.extend((e.body.len() as u32).to_be_bytes());
        b.extend(e.body.as_bytes());
        Ok(VerifiedEvent {
            event: e,
            lease: l,
            frame: sign(b, author),
        })
    }

    /// Supply the authenticated transport peer and active channel from
    /// trusted local state. Reject oversized frames before network allocation.
    pub fn open(
        &self,
        frame: &[u8],
        peer: Key,
        channel: Id,
        now: u64,
    ) -> Result<VerifiedEvent, Error> {
        if frame.len() > MAX_FRAME {
            return Err(Error::Size);
        }
        let mut r = Reader(frame);
        r.header(MESSAGE)?;
        let l = self.verify_lease(r.take(LEASE_LEN)?, peer, now)?;
        verify_signature(&l.signing_key, frame)?;
        if r.array::<2>()? != [1, 1] {
            return Err(Error::Unsupported);
        }
        let channel_id = r.array()?;
        if channel_id != channel {
            return Err(Error::Scope);
        }
        let e = Event {
            room_id: l.room_id,
            author_id: l.author_id,
            epoch: l.epoch,
            device: l.device,
            channel_id,
            event_id: r.array()?,
            author_seq: r.number()?,
            lamport: r.number()?,
            created_at: r.number()?,
            reply_to: match r.byte()? {
                0 => None,
                1 => Some(r.array()?),
                _ => return Err(Error::Malformed),
            },
            body: {
                let len = u32::from_be_bytes(r.array()?) as usize;
                if len > MAX_TEXT || r.0.len() != len + 64 {
                    return Err(Error::Size);
                }
                std::str::from_utf8(r.take(len)?)
                    .map_err(|_| Error::Body)?
                    .to_owned()
            },
        };
        validate(&e, &l, now)?;
        Ok(VerifiedEvent {
            event: e,
            lease: l,
            frame: frame.to_owned(),
        })
    }
}

fn validate(e: &Event, l: &Lease, now: u64) -> Result<(), Error> {
    if e.created_at < l.issued_at || e.created_at > now {
        return Err(Error::Stale);
    }
    if !counter(e.author_seq) || !counter(e.lamport) {
        return Err(Error::Counter);
    }
    if e.channel_id == [0; 16]
        || e.event_id == [0; 16]
        || e.reply_to == Some(e.event_id)
        || e.reply_to == Some([0; 16])
    {
        return Err(Error::Scope);
    }
    if e.body.len() > MAX_TEXT {
        return Err(Error::Size);
    }
    if e.body.trim().is_empty() || e.body.contains('\0') {
        return Err(Error::Body);
    }
    Ok(())
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        if self.0.len() < n {
            return Err(Error::Malformed);
        }
        let (part, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(part)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        self.take(N)?.try_into().map_err(|_| Error::Malformed)
    }
    fn byte(&mut self) -> Result<u8, Error> {
        Ok(self.array::<1>()?[0])
    }
    fn number(&mut self) -> Result<u64, Error> {
        Ok(u64::from_be_bytes(self.array()?))
    }
    fn header(&mut self, magic: &[u8; 8]) -> Result<(), Error> {
        if &self.array::<8>()? != magic {
            return Err(Error::Malformed);
        }
        if self.byte()? != VERSION {
            return Err(Error::Version);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
