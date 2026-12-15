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
    /// Find an invite in text as people actually paste it: wrapped by a chat
    /// app, quoted, in angle brackets, followed by punctuation, or as the
    /// code after `#` alone. A link to any other page is still refused, and
    /// the result passes [`Invite::parse`].
    pub fn find(text: &str) -> Option<Self> {
        let token = match text.find(LINK) {
            Some(at) => &text[at + LINK.len()..],
            None if text.contains("://") => return None,
            None => text.trim().trim_start_matches('#'),
        };
        let code: String = token
            .trim_start()
            .chars()
            .filter(|c| !c.is_whitespace())
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .collect();
        (!code.is_empty())
            .then(|| Self::parse(&format!("{LINK}{code}")))
            .flatten()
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
mod find_tests {
    use super::*;
    fn sample() -> Invite {
        Invite {
            room: "ab".repeat(16),
            host: hex(&SigningKey::from_bytes(&[7; 32]).verifying_key().to_bytes()),
            nonce: "cd".repeat(32),
            relay: 1,
        }
    }
    #[test]
    fn find_accepts_links_as_people_paste_them() {
        let link = sample().link();
        let code = link.strip_prefix(LINK).unwrap();
        let (head, tail) = code.split_at(40);
        for text in [
            link.clone(),
            format!("  {link}\n"),
            format!("<{link}>"),
            format!("Join here: {link}."),
            format!("\"{link}\""),
            format!("{LINK}{head}\n{tail}"),
            format!("{LINK}{head} {tail}"),
            code.to_owned(),
            format!("#{code}"),
        ] {
            let found = Invite::find(&text).unwrap_or_else(|| panic!("{text:?}"));
            assert_eq!(found.link(), link);
        }
    }
    #[test]
    fn find_refuses_other_pages_and_damaged_codes() {
        let link = sample().link();
        let code = link.strip_prefix(LINK).unwrap();
        for text in [
            link.replace("moneytosms", "untrusted"),
            format!("https://example.org/#{code}"),
            code[..code.len() - 3].to_owned(),
            String::new(),
            "hello".into(),
        ] {
            assert!(Invite::find(&text).is_none(), "{text:?}");
        }
    }
}
