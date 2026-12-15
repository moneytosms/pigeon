//! One codec for a native or browser participant. The host is an admitted
//! participant, not the Iroh relay. Only an authenticated link to that pinned
//! host may supply receipts. A roster is trusted only when the pinned host
//! signed it, so admitted native members can pass it to each other and keep
//! talking for the rest of its lease while the host is away.
#![forbid(unsafe_code)]
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ed25519_dalek::{Signature, Signer, VerifyingKey};
pub use pigeon_core::SigningKey;
use serde::{Deserialize, Serialize};
use std::fmt::Write;

pub const ALPN: &[u8] = b"pigeon/team/1";
/// Member-to-member delivery while the host is unreachable.
pub const PEER_ALPN: &[u8] = b"pigeon/team-peer/1";
/// A host-signed roster authorizes direct delivery for at most this long.
pub const LEASE: u64 = 3600;
/// Clock skew tolerated for issue and send times, in seconds.
pub const SKEW: u64 = 300;
pub const LINK: &str = "https://moneytosms.github.io/pigeon/guest/#";
pub const PAGE: usize = 16;
pub const MAX_MEMBERS: usize = 10;
pub const MAX_REQUEST: usize = 16 * 1024;
pub const MAX_RESPONSE: usize = 200 * 1024;
pub const RELAYS: [&str; 4] = [
    "https://use1-1.relay.n0.iroh.link./",
    "https://usw1-1.relay.n0.iroh.link./",
    "https://euc1-1.relay.n0.iroh.link./",
    "https://aps1-1.relay.n0.iroh.link./",
];

pub fn hex(bytes: &[u8]) -> String {
    let mut result = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(result, "{b:02x}");
    }
    result
}
pub fn valid_id(id: &str, n: usize) -> bool {
    id.len() == n
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
pub fn key(id: &str) -> Option<[u8; 32]> {
    if !valid_id(id, 64) {
        return None;
    }
    let mut k = [0; 32];
    for (i, b) in k.iter_mut().enumerate() {
        *b = u8::from_str_radix(&id[i * 2..i * 2 + 2], 16).ok()?;
    }
    VerifyingKey::from_bytes(&k)
        .ok()
        .filter(|k| !k.is_weak())
        .map(|_| k)
}
fn safe(c: char) -> bool {
    !c.is_control()
        && !matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
}
pub fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s == s.trim()
        && s.len() <= 100
        && s.chars().count() <= 40
        && s.chars().all(safe)
}

fn signed_by(author: &str, bytes: &[u8], signature: &str) -> bool {
    if signature.len() != 86 {
        return false;
    }
    let Some(k) = key(author).and_then(|k| VerifyingKey::from_bytes(&k).ok()) else {
        return false;
    };
    let Some(sig) = B64
        .decode(signature)
        .ok()
        .and_then(|b| Signature::from_slice(&b).ok())
    else {
        return false;
    };
    k.verify_strict(bytes, &sig).is_ok()
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invite {
    pub room: String,
    pub host: String,
    pub nonce: String,
    pub relay: u8,
}
impl Invite {
    pub fn link(&self) -> String {
        format!(
            "{LINK}{}",
            B64.encode(serde_json::to_vec(self).expect("typed invite"))
        )
    }
    pub fn parse(link: &str) -> Option<Self> {
        if link.len() > 768 {
            return None;
        }
        let bytes = B64.decode(link.strip_prefix(LINK)?).ok()?;
        let i: Self = serde_json::from_slice(&bytes).ok()?;
        key(&i.host)?;
        (valid_id(&i.room, 32)
            && valid_id(&i.nonce, 64)
            && usize::from(i.relay) < RELAYS.len()
            && i.link() == link)
            .then_some(i)
    }
}

#[derive(Clone, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub room: String,
    pub id: String,
    pub author: String,
    pub name: String,
    pub text: String,
    pub at: u64,
    pub kind: String,
    pub target: Option<String>,
    pub reply_to: Option<String>,
}
impl Message {
    fn valid(&self) -> bool {
        valid_id(&self.room, 32)
            && valid_id(&self.id, 32)
            && valid_name(&self.name)
            && self.at > 0
            && self.at < i64::MAX as u64
            && self.text.len() <= 4096
            && !self.text.trim().is_empty()
            && self.text.chars().filter(|c| *c == '\n').count() < 16
            && self.text.chars().all(|c| safe(c) || c == '\n')
            && match self.kind.as_str() {
                "human" => {
                    self.reply_to.is_none()
                        && self
                            .target
                            .as_ref()
                            .is_none_or(|t| t != &self.author && key(t).is_some())
                }
                "ask_status" => {
                    matches!(self.text.as_str(), "declined" | "failed")
                        && self.target.is_none()
                        && self.reply_to.as_ref().is_some_and(|id| valid_id(id, 32))
                }
                "pigeon" => {
                    self.target.is_none()
                        && self.reply_to.as_ref().is_some_and(|id| valid_id(id, 32))
                }
                _ => false,
            }
    }
    fn signing_bytes(&self) -> Vec<u8> {
        let mut b = b"PIGEON-TEAM-MESSAGE-V1\0".to_vec();
        serde_json::to_writer(&mut b, self).expect("typed message");
        b
    }
    pub fn sign(self, k: &SigningKey) -> Option<Signed> {
        if !self.valid() || self.author != hex(&k.verifying_key().to_bytes()) {
            return None;
        }
        let signature = B64.encode(k.sign(&self.signing_bytes()).to_bytes());
        Some(Signed {
            message: self,
            signature,
        })
    }
}

#[derive(Clone, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Signed {
    pub message: Message,
    pub signature: String,
}
impl Signed {
    pub fn verify(&self, room: &str) -> bool {
        let m = &self.message;
        m.room == room && m.valid() && signed_by(&m.author, &m.signing_bytes(), &self.signature)
    }
}

/// One admitted native member in a host-signed roster. Browser guests are
/// never listed: a tab cannot accept member-to-member connections.
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Seat {
    pub id: String,
    pub name: String,
    pub relay: u8,
}
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Roster {
    pub room: String,
    pub host: String,
    pub revision: u64,
    pub issued: u64,
    pub expires: u64,
    pub members: Vec<Seat>,
}
impl Roster {
    fn valid(&self) -> bool {
        valid_id(&self.room, 32)
            && self.revision > 0
            && self.revision < i64::MAX as u64
            && self.issued > 0
            && self.expires > self.issued
            && self.expires - self.issued <= LEASE
            && self.members.len() <= MAX_MEMBERS
            && self.members.iter().any(|m| m.id == self.host)
            && self.members.iter().enumerate().all(|(i, m)| {
                key(&m.id).is_some()
                    && valid_name(&m.name)
                    && usize::from(m.relay) < RELAYS.len()
                    && !self.members[..i].iter().any(|o| o.id == m.id)
            })
    }
    fn signing_bytes(&self) -> Vec<u8> {
        let mut b = b"PIGEON-TEAM-ROSTER-V1\0".to_vec();
        serde_json::to_writer(&mut b, self).expect("typed roster");
        b
    }
    pub fn sign(self, k: &SigningKey) -> Option<SignedRoster> {
        if !self.valid() || self.host != hex(&k.verifying_key().to_bytes()) {
            return None;
        }
        let signature = B64.encode(k.sign(&self.signing_bytes()).to_bytes());
        Some(SignedRoster {
            roster: self,
            signature,
        })
    }
    pub fn seat(&self, id: &str) -> Option<&Seat> {
        self.members.iter().find(|m| m.id == id)
    }
    /// True while the lease authorizes traffic at `now` (seconds).
    pub fn live(&self, now: u64) -> bool {
        self.issued <= now.saturating_add(SKEW) && now < self.expires
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SignedRoster {
    pub roster: Roster,
    pub signature: String,
}
impl SignedRoster {
    /// Checks the signature against the host pinned by the invitation, never
    /// against a key named inside the roster alone.
    pub fn verify(&self, room: &str, host: &str) -> bool {
        let r = &self.roster;
        r.room == room
            && r.host == host
            && r.valid()
            && signed_by(host, &r.signing_bytes(), &self.signature)
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub guest: bool,
    pub online: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub room: String,
    pub name: String,
    pub guest: bool,
    pub nonce: Option<String>,
    pub after: u64,
    pub post: Option<Signed>,
    /// The sender's home relay index, so peers can reach it directly.
    #[serde(default)]
    pub relay: Option<u8>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Response {
    Pending,
    Declined,
    Removed,
    Rejected {
        id: String,
    },
    Open {
        name: String,
        members: Vec<Member>,
        events: Vec<(u64, Signed)>,
        accepted: Option<String>,
        #[serde(default)]
        roster: Option<SignedRoster>,
    },
}
impl Response {
    pub fn verify(&self, room: &str, host: &str, me: &str, after: u64) -> bool {
        let Self::Open {
            name,
            members,
            events,
            roster,
            ..
        } = self
        else {
            return true;
        };
        if roster.as_ref().is_some_and(|r| !r.verify(room, host))
            || !valid_name(name)
            || members.len() > MAX_MEMBERS
            || events.len() > PAGE
            || !members.iter().any(|m| m.id == host && !m.guest)
            || !members.iter().any(|m| m.id == me)
        {
            return false;
        }
        for (idx, member) in members.iter().enumerate() {
            if key(&member.id).is_none()
                || !valid_name(&member.name)
                || members[..idx].iter().any(|m| m.id == member.id)
            {
                return false;
            }
        }
        let mut cursor = after;
        for (seq, signed) in events {
            if *seq <= cursor || *seq >= i64::MAX as u64 || !signed.verify(room) {
                return false;
            }
            cursor = *seq;
        }
        true
    }
}

/// A member pushes its own signed message (or only its newest roster) to
/// another member while the host is unreachable. The receiver authenticates
/// the connection, so the post must be authored by the connected peer.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeerRequest {
    pub room: String,
    pub roster: SignedRoster,
    pub post: Option<Signed>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum PeerResponse {
    /// The receiver holds a live roster naming both sides. `accepted` is
    /// sent only after the post was committed (or was already present).
    Open {
        roster: SignedRoster,
        accepted: Option<String>,
    },
    Rejected {
        id: String,
    },
    /// No direct delivery: unknown room, expired lease or not a member. A
    /// newer host-signed roster is returned when the receiver holds one.
    Closed {
        roster: Option<SignedRoster>,
    },
}
