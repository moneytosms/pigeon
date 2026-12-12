//! Device identity contract. No system backend has passed review yet.
//! See docs/identity.md for the requirements to enable a platform backend.
#![forbid(unsafe_code)]

use pigeon_core::{Event, Id, Key, Lease, Room, SigningKey, VerifiedEvent};
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"PGVAULT\0";
const VERSION: u8 = 1;
const SIGN: u8 = 1;
const TRANSPORT: u8 = 2;
// The binary record has no length prefixes or optional fields.
const ACCOUNT: std::ops::Range<usize> = 9..25;
const SIGN_TAG: usize = ACCOUNT.end;
const SIGN_SEED: std::ops::Range<usize> = SIGN_TAG + 1..SIGN_TAG + 33;
const TRANSPORT_TAG: usize = SIGN_SEED.end;
const TRANSPORT_SEED: std::ops::Range<usize> = TRANSPORT_TAG + 1..TRANSPORT_TAG + 33;
const LEN: usize = TRANSPORT_SEED.end;

/// This is local device scope, not a username, room ID or network selector.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Scope(Id);

impl Scope {
    pub fn new(id: Id) -> Result<Self, Error> {
        if id == [0; 16] {
            return Err(Error::Invalid);
        }
        Ok(Self(id))
    }
    pub fn generate() -> Result<Self, Error> {
        let mut id = [0; 16];
        getrandom::fill(&mut id).map_err(|_| Error::Entropy)?;
        Self::new(id)
    }
    pub fn id(self) -> Id {
        self.0
    }
}

/// Persist only this public pin in independently trusted local state.
/// It is not a credential or a grant of room membership.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pin {
    pub scope: Scope,
    pub signing: Key,
    pub transport: Key,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    Missing,
    AlreadyExists,
    Entropy,
    Invalid,
    Mismatch,
    /// Insertion succeeded but read-back failed. Never recreate on error.
    Unconfirmed(Pin),
}

// A backend must be reviewed in this crate. No downstream feature flag,
// caller-provided file, process, environment variable or IPC-selected store.
trait Backend: Send {
    /// Atomic, create-only. Never overwrite, including under contention.
    fn insert(&mut self, scope: Scope, record: &[u8; LEN]) -> Result<(), Error>;
    /// Return actual record length, never a truncated success. Reject
    /// oversized records at the OS boundary, before allocating or copying.
    fn read(&mut self, scope: Scope, out: &mut [u8; LEN]) -> Result<usize, Error>;
}

pub struct Vault {
    backend: Box<dyn Backend>,
}

impl Vault {
    /// No supported OS vault yet. Failure is final, not an invitation to
    /// write a file, switch profiles, or fall back to an ephemeral device.
    pub fn system() -> Result<Self, Error> {
        Err(Error::Unavailable)
    }

    /// First setup only. Both secrets live in a single atomic record.
    pub fn create(&mut self, scope: Scope) -> Result<Identity, Error> {
        let mut record = Zeroizing::new([0u8; LEN]);
        record[..8].copy_from_slice(MAGIC);
        record[8] = VERSION;
        record[ACCOUNT].copy_from_slice(&scope.0);
        record[SIGN_TAG] = SIGN;
        record[TRANSPORT_TAG] = TRANSPORT;
        getrandom::fill(&mut record[SIGN_SEED]).map_err(|_| Error::Entropy)?;
        getrandom::fill(&mut record[TRANSPORT_SEED]).map_err(|_| Error::Entropy)?;
        let expected = Identity::decode(scope, &record)?.pin();
        self.backend.insert(scope, &record)?;
        drop(record);
        self.open(expected)
            .map_err(|_| Error::Unconfirmed(expected))
    }

    /// Never generates a new key or trusts a pin supplied by a peer.
    pub fn open(&mut self, expected: Pin) -> Result<Identity, Error> {
        let mut record = Zeroizing::new([0u8; LEN]);
        if self.backend.read(expected.scope, &mut record)? != LEN {
            return Err(Error::Invalid);
        }
        let identity = Identity::decode(expected.scope, &record)?;
        if identity.pin != expected {
            return Err(Error::Mismatch);
        }
        Ok(identity)
    }
}

/// Neither clonable nor printable. Never yields a raw key or signs arbitrary
/// bytes. Transport private material is not retained by this handle.
pub struct Identity {
    pin: Pin,
    signer: SigningKey,
}

impl Identity {
    fn decode(scope: Scope, record: &[u8; LEN]) -> Result<Self, Error> {
        if &record[..8] != MAGIC
            || record[8] != VERSION
            || record[ACCOUNT] != scope.0
            || record[SIGN_TAG] != SIGN
            || record[TRANSPORT_TAG] != TRANSPORT
        {
            return Err(Error::Invalid);
        }
        let derive = |bytes: &[u8]| {
            let seed: &[u8; 32] = bytes.try_into().map_err(|_| Error::Invalid)?;
            if seed == &[0; 32] {
                return Err(Error::Invalid);
            }
            Ok(SigningKey::from_bytes(seed))
        };
        let signer = derive(&record[SIGN_SEED])?;
        let device = derive(&record[TRANSPORT_SEED])?;
        let signing = signer.verifying_key();
        let transport = device.verifying_key();
        if signing == transport || signing.is_weak() || transport.is_weak() {
            return Err(Error::Invalid);
        }
        Ok(Self {
            pin: Pin {
                scope,
                signing: signing.to_bytes(),
                transport: transport.to_bytes(),
            },
            signer,
        })
    }

    pub fn pin(&self) -> Pin {
        self.pin
    }

    /// Trusted owner call after admission. Enforce this device's binding
    /// even if an owner accidentally supplies a different endpoint.
    pub fn issue(
        &self,
        room: &Room,
        lease: Lease,
        now: u64,
    ) -> Result<Vec<u8>, pigeon_core::Error> {
        if (lease.signing_key == self.pin.signing) != (lease.device == self.pin.transport)
            || lease.device == self.pin.signing
            || lease.signing_key == self.pin.transport
            || lease.device == lease.signing_key
        {
            return Err(pigeon_core::Error::Identity);
        }
        room.issue(lease, &self.signer, now)
    }

    pub fn seal(
        &self,
        room: &Room,
        lease: &[u8],
        event: Event,
        now: u64,
    ) -> Result<VerifiedEvent, pigeon_core::Error> {
        if event.device != self.pin.transport {
            return Err(pigeon_core::Error::Identity);
        }
        room.seal(lease, &self.signer, event, now)
    }
}

#[cfg(test)]
mod tests;
