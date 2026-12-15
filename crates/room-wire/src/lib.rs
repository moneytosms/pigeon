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
/// A host may list up to this many of its own relays in an invite.
pub const MAX_RELAYS: usize = 4;
/// Per relay URL, in canonical form. Four of these still fit in a link of at
/// most 768 bytes whose fragment stays under the guest page's 700 characters.
pub const MAX_RELAY_URL: usize = 64;

/// Canonical relay URL: `https://host[:port]/`, lowercase DNS name, no
/// credentials, path, query or fragment, no IP literal, no default port.
/// A trailing dot on the name is allowed (the built-in relays use one).
pub fn valid_relay(url: &str) -> bool {
    let Some(authority) = url
        .strip_prefix("https://")
        .and_then(|rest| rest.strip_suffix('/'))
    else {
        return false;
    };
    if url.len() > MAX_RELAY_URL || authority.contains('/') {
        return false;
    }
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    if let Some(port) = port
        && (port.is_empty()
            || port.starts_with('0')
            || !port.bytes().all(|b| b.is_ascii_digit())
            || port.parse::<u16>().is_err()
            || port == "443")
    {
        return false;
    }
    let name = host.strip_suffix('.').unwrap_or(host);
    let labels: Vec<&str> = name.split('.').collect();
    name.len() <= 253
        && labels.len() >= 2
        && name != "localhost"
        && !name.ends_with(".localhost")
        && labels.iter().all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
        // Rejects IPv4 literals: a top-level domain is never all digits.
        && !labels
            .last()
            .is_some_and(|l| l.bytes().all(|b| b.is_ascii_digit()))
}
/// Owner input to canonical form: lowercase, trailing slash, no `:443`.
/// Everything else must already be valid; nothing is guessed or stripped.
pub fn normalize_relay(input: &str) -> Option<String> {
    if !input.is_ascii() {
        return None;
    }
    let mut url = input.to_ascii_lowercase();
    if !url.ends_with('/') {
        url.push('/');
    }
    if let Some(stripped) = url.strip_suffix(":443/") {
        url = format!("{stripped}/");
    }
    valid_relay(&url).then_some(url)
}
/// A host's own list: one to MAX_RELAYS distinct canonical URLs.
pub fn valid_relays(list: &[String]) -> bool {
    (1..=MAX_RELAYS).contains(&list.len())
        && list.iter().all(|u| valid_relay(u))
        && list.iter().enumerate().all(|(i, u)| !list[..i].contains(u))
}
/// Try order for a joiner: the host's list (or the built-ins when the invite
/// names none), starting at the host's home relay and wrapping around.
pub fn relay_order(custom: Option<&[String]>, start: u8) -> Vec<String> {
    let list: Vec<String> = match custom {
        Some(list) if !list.is_empty() => list.to_vec(),
        _ => RELAYS.iter().map(|s| s.to_string()).collect(),
    };
    let start = usize::from(start) % list.len();
    list[start..]
        .iter()
        .chain(&list[..start])
        .cloned()
        .collect()
}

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
    /// Index of the host's home relay in `relays`, or in RELAYS when absent.
    pub relay: u8,
    /// The host's own relays. Absent for the built-ins, so those links are
    /// byte-for-byte what older versions produced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relays: Option<Vec<String>>,
}
impl Invite {
    /// Relays to try, in order. Never anything the host did not list.
    pub fn candidates(&self) -> Vec<String> {
        relay_order(self.relays.as_deref(), self.relay)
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
            && match &i.relays {
                Some(list) => valid_relays(list) && usize::from(i.relay) < list.len(),
                None => usize::from(i.relay) < RELAYS.len(),
            }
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
    fn invite(relays: Option<Vec<String>>, relay: u8) -> Invite {
        Invite {
            room: "ab".repeat(16),
            host: "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a".into(),
            nonce: "cd".repeat(32),
            relay,
            relays,
        }
    }
    #[test]
    fn builtin_invite_is_unchanged_and_round_trips() {
        let i = invite(None, 2);
        let link = i.link();
        // The exact shape older versions produced: no `relays` key at all.
        let json = B64.decode(link.strip_prefix(LINK).unwrap()).unwrap();
        assert_eq!(
            String::from_utf8(json).unwrap(),
            format!(
                r#"{{"room":"{}","host":"{}","nonce":"{}","relay":2}}"#,
                i.room, i.host, i.nonce
            )
        );
        let parsed = Invite::parse(&link).unwrap();
        assert!(parsed.relays.is_none());
        assert_eq!(parsed.candidates()[0], RELAYS[2]);
        assert_eq!(parsed.candidates().len(), RELAYS.len());
        assert!(Invite::parse(&invite(None, 4).link()).is_none());
    }
    #[test]
    fn custom_invite_round_trips_and_stays_in_bounds() {
        let list = vec![
            "https://relay.example.org/".to_string(),
            "https://backup.example.net:8443/".to_string(),
        ];
        let link = invite(Some(list.clone()), 1).link();
        let parsed = Invite::parse(&link).unwrap();
        assert_eq!(parsed.relays.as_ref(), Some(&list));
        assert_eq!(parsed.candidates(), vec![list[1].clone(), list[0].clone()]);
        // Index must point inside the host's own list.
        assert!(Invite::parse(&invite(Some(list.clone()), 2).link()).is_none());
        // An empty list is not a way to say "built-ins".
        assert!(Invite::parse(&invite(Some(vec![]), 0).link()).is_none());
        // A non-canonical spelling of the same relay changes the bytes and fails.
        let upper = invite(Some(vec!["https://Relay.example.org/".into()]), 0).link();
        assert!(Invite::parse(&upper).is_none());
        // Largest allowed invite fits the existing link and fragment limits.
        let long: Vec<String> = (0..MAX_RELAYS)
            .map(|n| {
                let url = format!("https://r{n}.{}.example:65535/", "a".repeat(38));
                assert_eq!(url.len(), MAX_RELAY_URL, "{url}");
                url
            })
            .collect();
        let link = invite(Some(long), 3).link();
        assert!(link.len() <= 768, "{}", link.len());
        assert!(link.len() - LINK.len() <= 700);
        assert!(Invite::parse(&link).is_some());
        let too_many: Vec<String> = (0..=MAX_RELAYS)
            .map(|n| format!("https://r{n}.example.org/"))
            .collect();
        assert!(Invite::parse(&invite(Some(too_many), 0).link()).is_none());
        let dup = vec![list[0].clone(), list[0].clone()];
        assert!(Invite::parse(&invite(Some(dup), 0).link()).is_none());
    }
    #[test]
    fn old_and_unknown_fields() {
        // A link written by an older version still parses.
        let old = format!(
            "{LINK}{}",
            B64.encode(format!(
                r#"{{"room":"{}","host":"d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a","nonce":"{}","relay":0}}"#,
                "ab".repeat(16),
                "cd".repeat(32)
            ))
        );
        assert!(Invite::parse(&old).is_some());
        let extra = old.replace(LINK, "");
        let mut v: serde_json::Value = serde_json::from_slice(&B64.decode(extra).unwrap()).unwrap();
        v["relay_only"] = true.into();
        let link = format!("{LINK}{}", B64.encode(v.to_string()));
        assert!(Invite::parse(&link).is_none());
        // `relays: null` is not the canonical encoding of "built-ins".
        v.as_object_mut().unwrap().remove("relay_only");
        v["relays"] = serde_json::Value::Null;
        let link = format!("{LINK}{}", B64.encode(v.to_string()));
        assert!(Invite::parse(&link).is_none());
    }
    #[test]
    fn relay_urls() {
        for ok in RELAYS {
            assert!(valid_relay(ok), "{ok}");
        }
        for ok in [
            "https://relay.example.org/",
            "https://relay.example.org:8443/",
            "https://a-b.c1.example/",
        ] {
            assert!(valid_relay(ok), "{ok}");
        }
        let long = format!("https://{}.example/", "a".repeat(60));
        for bad in [
            "",
            "http://relay.example.org/",
            "https://relay.example.org",
            "https://user@relay.example.org/",
            "https://user:pw@relay.example.org/",
            "https://relay.example.org/path/",
            "https://relay.example.org/?q=1",
            "https://relay.example.org/#f",
            "https://Relay.example.org/",
            "https://relay.example.org:443/",
            "https://relay.example.org:0/",
            "https://relay.example.org:08443/",
            "https://relay.example.org:70000/",
            "https://relay.example.org:/",
            "https://localhost/",
            "https://relay.localhost/",
            "https://127.0.0.1/",
            "https://[::1]/",
            "https://relay/",
            "https://relay..example/",
            "https://-relay.example/",
            "https://relay.example.org /",
            "wss://relay.example.org/",
            long.as_str(),
        ] {
            assert!(!valid_relay(bad), "{bad}");
        }
        assert_eq!(
            normalize_relay("HTTPS://Relay.Example.org").as_deref(),
            Some("https://relay.example.org/")
        );
        assert_eq!(
            normalize_relay("https://relay.example.org:443").as_deref(),
            Some("https://relay.example.org/")
        );
        for bad in [
            "http://relay.example.org",
            "https://u@relay.example.org",
            "https://relay.example.org/x",
            " https://relay.example.org",
            "https://rélay.example.org",
        ] {
            assert_eq!(normalize_relay(bad), None, "{bad}");
        }
    }
    #[test]
    fn fallback_order() {
        assert_eq!(relay_order(None, 1)[0], RELAYS[1]);
        assert_eq!(relay_order(None, 1)[3], RELAYS[0]);
        let list = vec![
            "https://a.example/".to_string(),
            "https://b.example/".to_string(),
        ];
        assert_eq!(relay_order(Some(&list), 0), list);
        // Built-ins are reached only when the host listed them.
        assert!(relay_order(Some(&list), 1).iter().all(|u| list.contains(u)));
        assert_eq!(relay_order(Some(&[]), 0).len(), RELAYS.len());
    }
}
