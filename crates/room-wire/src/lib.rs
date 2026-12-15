//! One codec for a native or browser participant. The host is an admitted
//! participant, not the Iroh relay. Only an authenticated link to that pinned
//! host may supply roster and receipt information.
#![forbid(unsafe_code)]
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ed25519_dalek::{Signature, Signer, VerifyingKey};
pub use pigeon_core::SigningKey;
use serde::{Deserialize, Serialize};
use std::fmt::Write;

pub const ALPN: &[u8] = b"pigeon/team/1";
pub const LINK: &str = "https://moneytosms.github.io/pigeon/guest/#";
pub const PAGE: usize = 16;
pub const MAX_MEMBERS: usize = 10;
pub const MAX_REQUEST: usize = 16 * 1024;
pub const MAX_RESPONSE: usize = 200 * 1024;
/// Invite lifetime bounds in seconds. The host stores and enforces the
/// deadline; the link repeats it only so a joiner can refuse a stale link.
pub const INVITE_DEFAULT_SECS: u64 = 24 * 60 * 60;
pub const INVITE_MIN_SECS: u64 = 5 * 60;
pub const INVITE_MAX_SECS: u64 = 7 * 24 * 60 * 60;
/// A joiner refuses a link only once it is this far past its deadline, so a
/// slightly fast local clock does not reject a link the host still accepts.
pub const INVITE_CLOCK_SKEW_SECS: u64 = 5 * 60;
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

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invite {
    pub room: String,
    pub host: String,
    pub nonce: String,
    pub relay: u8,
    /// Unix seconds after which the host declines redemption. Absent in
    /// links made before invites expired; the host still enforces its own
    /// stored deadline for those.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<u64>,
}
impl Invite {
    /// True when the link states a deadline that passed more than
    /// [`INVITE_CLOCK_SKEW_SECS`] ago. Advisory only: the host decides.
    pub fn expired(&self, now: u64) -> bool {
        self.expires
            .is_some_and(|end| now >= end.saturating_add(INVITE_CLOCK_SKEW_SECS))
    }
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
            && i.expires.is_none_or(|t| t > 0 && t < i64::MAX as u64)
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
        if m.room != room || !m.valid() || self.signature.len() != 86 {
            return false;
        }
        let Some(k) = key(&m.author).and_then(|k| VerifyingKey::from_bytes(&k).ok()) else {
            return false;
        };
        let Some(sig) = B64
            .decode(&self.signature)
            .ok()
            .and_then(|b| Signature::from_slice(&b).ok())
        else {
            return false;
        };
        k.verify_strict(&m.signing_bytes(), &sig).is_ok()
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
    },
}
impl Response {
    pub fn verify(&self, room: &str, host: &str, me: &str, after: u64) -> bool {
        let Self::Open {
            name,
            members,
            events,
            ..
        } = self
        else {
            return true;
        };
        if !valid_name(name)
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

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(expires: Option<u64>) -> Invite {
        Invite {
            room: "ab".repeat(16),
            host: hex(&SigningKey::from_bytes(&[7; 32]).verifying_key().to_bytes()),
            nonce: "cd".repeat(32),
            relay: 1,
            expires,
        }
    }
    #[test]
    fn invite_link_round_trip_with_and_without_expiry() {
        let stamped = sample(Some(1_800_000_000));
        let parsed = Invite::parse(&stamped.link()).unwrap();
        assert_eq!(parsed.expires, Some(1_800_000_000));
        assert_eq!(parsed.link(), stamped.link());
        // A link made before expiry existed carries no field and still parses.
        let legacy = sample(None).link();
        assert!(
            !B64.decode(legacy.strip_prefix(LINK).unwrap())
                .map(|b| String::from_utf8(b).unwrap().contains("expires"))
                .unwrap()
        );
        assert_eq!(Invite::parse(&legacy).unwrap().expires, None);
    }
    #[test]
    fn invite_expiry_is_validated_and_compared_with_skew() {
        let encode = |json: String| format!("{LINK}{}", B64.encode(json));
        let base = serde_json::to_value(sample(None)).unwrap();
        for bad in [json_expires(&base, "null"), json_expires(&base, "0")] {
            assert!(Invite::parse(&encode(bad)).is_none());
        }
        assert!(Invite::parse(&encode(json_expires(&base, "\"soon\""))).is_none());
        let i = sample(Some(1000));
        assert!(!i.expired(999));
        assert!(!i.expired(1000 + INVITE_CLOCK_SKEW_SECS - 1));
        assert!(i.expired(1000 + INVITE_CLOCK_SKEW_SECS));
        assert!(!sample(None).expired(u64::MAX));
    }
    fn json_expires(base: &serde_json::Value, raw: &str) -> String {
        let mut s = base.to_string();
        s.pop();
        format!("{s},\"expires\":{raw}}}")
    }
}
