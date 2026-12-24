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

/// Room protocol spoken by this build. Bump it, and the ALPN below, whenever
/// a peer on the previous protocol could no longer parse what we send.
/// Protocols 3 and 4 add optional boards and presence, sent only after the
/// other peer advertises support, so the ALPN stays at 2.
pub const PROTOCOL: u32 = 4;
/// Oldest protocol a host still serves. A newer joiner is told to update.
pub const MIN_PROTOCOL: u32 = 2;
const _: () = assert!(MIN_PROTOCOL <= PROTOCOL);
/// Pigeon release this build belongs to (kept equal to the CLI and desktop
/// versions by a test). Peers use it only for an "update available" hint.
pub const APP_VERSION: &str = "0.10.0";
pub const ALPN: &[u8] = b"pigeon/team/2";
/// First room protocol that carries shared team boards.
pub const BOARD_PROTOCOL: u32 = 3;
/// First protocol carrying optional presence information.
pub const PRESENCE_PROTOCOL: u32 = 4;
/// Bytes in one shared board post. Matches the board crate's encoder.
pub const MAX_BOARD_TEXT: usize = 3800;
/// The first room protocol. A host accepts it only to recognise an out of
/// date member and close the connection; nothing from a room is sent on it.
pub const ALPN_V1: &[u8] = b"pigeon/team/1";
/// QUIC application close code for "this peer's Pigeon is out of date".
pub const CLOSE_OUTDATED: u32 = 426;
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
/// Invite lifetime bounds in seconds. The host stores and enforces the
/// deadline; the link repeats it only so a joiner can refuse a stale link.
pub const INVITE_DEFAULT_SECS: u64 = 24 * 60 * 60;
pub const INVITE_MIN_SECS: u64 = 5 * 60;
pub const INVITE_MAX_SECS: u64 = 7 * 24 * 60 * 60;
/// A joiner refuses a link only once it is this far past its deadline, so a
/// slightly fast local clock does not reject a link the host still accepts.
pub const INVITE_CLOCK_SKEW_SECS: u64 = 5 * 60;
/// Upper bound on channels per room, archived ones included. Keeps the
/// host-signed channel list small enough to ride along with a sync page.
pub const MAX_CHANNELS: usize = 32;
/// Pinned message IDs per channel.
pub const MAX_PINS: usize = 50;
/// Bytes in a channel topic and in each structured context field.
pub const MAX_TOPIC: usize = 200;
pub const MAX_CONTEXT: usize = 200;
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
/// A short release string such as `0.9.0` or `1.2.0-rc.1`. Anything else
/// from a peer is ignored.
pub fn valid_app(s: &str) -> bool {
    version(s).is_some()
}
/// Semver precedence, with pre-releases ordered by plain string compare
/// (enough for `rc.1` style tags). `None` for a malformed string.
pub fn newer_app(a: &str, b: &str) -> Option<bool> {
    Some(version(a)? > version(b)?)
}
fn version(s: &str) -> Option<((u64, u64, u64), bool, &str)> {
    let tag = |t: &str| {
        !t.is_empty()
            && t.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    };
    if s.is_empty() || s.len() > 32 {
        return None;
    }
    let (core, build) = s.split_once('+').unwrap_or((s, "x"));
    let (core, pre) = match core.split_once('-') {
        Some((core, pre)) if tag(pre) => (core, pre),
        Some(_) => return None,
        None => (core, ""),
    };
    if !tag(build) {
        return None;
    }
    let mut parts = core.split('.').map(|p| {
        (!p.is_empty() && p.len() <= 9 && p.bytes().all(|b| b.is_ascii_digit()))
            .then(|| p.parse().ok())
            .flatten()
    });
    let triple = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() {
        return None;
    }
    // A release sorts after its own pre-releases.
    Some((triple, pre.is_empty(), pre))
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
/// A channel name: a visible label without spaces or a leading `#`, at most
/// 32 characters. A name may not look like a channel ID, so a lookup by ID or
/// name is never ambiguous. Uniqueness is case-insensitive (see `same_name`).
pub fn valid_channel_name(s: &str) -> bool {
    valid_name(s)
        && s.chars().count() <= 32
        && !s.starts_with('#')
        && !s.chars().any(char::is_whitespace)
        && !valid_id(&s.to_ascii_lowercase(), 32)
}
/// One line of plain, visible text: never markup, never instructions.
pub fn valid_note(s: &str, max: usize) -> bool {
    !s.is_empty() && s == s.trim() && s.len() <= max && s.chars().all(safe)
}
pub fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invite {
    pub room: String,
    pub host: String,
    pub nonce: String,
    /// Index of the host's home relay in `relays`, or in RELAYS when absent.
    pub relay: u8,
    /// Unix seconds after which the host declines redemption. Absent in
    /// links made before invites expired; the host still enforces its own
    /// stored deadline for those.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<u64>,
    /// Absent in invites made before protocol 2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<u32>,
    /// The host's own relays. Absent for the built-ins, so those links are
    /// byte-for-byte what older versions produced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relays: Option<Vec<String>>,
}
/// Why an invitation link was refused.
#[derive(Debug, PartialEq, Eq)]
pub enum InviteError {
    Invalid,
    /// Made by a newer Pigeon that speaks a protocol this build doesn't.
    NeedsUpdate,
}
impl Invite {
    /// Relays to try, in order. Never anything the host did not list.
    pub fn candidates(&self) -> Vec<String> {
        relay_order(self.relays.as_deref(), self.relay)
    }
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
        Self::check(link).ok()
    }
    /// Like `parse`, but says when the link only needs a newer Pigeon. The
    /// protocol number is read leniently first, so a future invite with extra
    /// fields is reported as such instead of as a broken link.
    pub fn check(link: &str) -> Result<Self, InviteError> {
        #[derive(Deserialize)]
        struct Version {
            protocol: Option<u32>,
        }
        let bad = InviteError::Invalid;
        if link.len() > 768 {
            return Err(bad);
        }
        let bytes = B64
            .decode(link.strip_prefix(LINK).ok_or(InviteError::Invalid)?)
            .map_err(|_| InviteError::Invalid)?;
        let v: Version = serde_json::from_slice(&bytes).map_err(|_| InviteError::Invalid)?;
        if v.protocol.is_some_and(|p| p > PROTOCOL) {
            return Err(InviteError::NeedsUpdate);
        }
        let i: Self = serde_json::from_slice(&bytes).map_err(|_| InviteError::Invalid)?;
        key(&i.host).ok_or(InviteError::Invalid)?;
        (valid_id(&i.room, 32)
            && valid_id(&i.nonce, 64)
            && match &i.relays {
                Some(list) => valid_relays(list) && usize::from(i.relay) < list.len(),
                None => usize::from(i.relay) < RELAYS.len(),
            }
            && i.expires.is_none_or(|t| t > 0 && t < i64::MAX as u64)
            && i.link() == link)
            .then_some(i)
            .ok_or(bad)
    }
    /// Find an invite in text as people actually paste it: wrapped by a chat
    /// app, quoted, in angle brackets, followed by punctuation, or as the
    /// code after `#` alone. A link to any other page is still refused, and
    /// the result passes [`Invite::parse`].
    pub fn find(text: &str) -> Option<Self> {
        Self::find_checked(text).ok()
    }
    /// [`Invite::find`], but says when the link only needs a newer Pigeon.
    pub fn find_checked(text: &str) -> Result<Self, InviteError> {
        let token = match text.find(LINK) {
            Some(at) => &text[at + LINK.len()..],
            None if text.contains("://") => return Err(InviteError::Invalid),
            None => text.trim().trim_start_matches('#'),
        };
        let code: String = token
            .trim_start()
            .chars()
            .filter(|c| !c.is_whitespace())
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .collect();
        if code.is_empty() {
            return Err(InviteError::Invalid);
        }
        Self::check(&format!("{LINK}{code}"))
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
    /// Absent means the room's `#general` channel, whose ID is the room ID.
    /// General is always encoded as absent, so messages from peers that
    /// predate channels keep their exact signing bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
}
impl Message {
    /// The channel this message belongs to. `#general` shares the room ID.
    pub fn channel_id(&self) -> &str {
        self.channel.as_deref().unwrap_or(&self.room)
    }
    fn valid(&self) -> bool {
        valid_id(&self.room, 32)
            && valid_id(&self.id, 32)
            && self
                .channel
                .as_ref()
                .is_none_or(|c| valid_id(c, 32) && c != &self.room)
            && valid_name(&self.name)
            && self.at > 0
            && self.at < i64::MAX as u64
            && self.text.len() <= 4096
            && !self.text.trim().is_empty()
            && self.text.chars().filter(|c| *c == '\n').count() < 16
            && self.text.chars().all(|c| safe(c) || c == '\n')
            && match self.kind.as_str() {
                // A human reply only names its parent. The host checks that
                // the parent exists in the same room before accepting it.
                "human" => {
                    self.reply_to
                        .as_ref()
                        .is_none_or(|id| valid_id(id, 32) && id != &self.id)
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
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Presence {
    pub status: String,
    pub mode: String,
    pub working: bool,
}
impl Presence {
    pub fn valid(&self) -> bool {
        self.status.len() <= 160
            && !self.status.chars().any(char::is_control)
            && matches!(self.mode.as_str(), "available" | "dnd" | "auto")
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub room: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presence: Option<Presence>,
    pub name: String,
    pub guest: bool,
    pub nonce: Option<String>,
    pub after: u64,
    pub post: Option<Signed>,
    /// Sender's room protocol. Absent only from builds before protocol 2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<u32>,
    /// Sender's Pigeon release, for the update hint only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// The sender's home relay index, so peers can reach it directly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<u8>,
    /// A member asks the host to remove it. Absent on ordinary syncs, so the
    /// encoding older hosts accept is unchanged.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub leave: bool,
    /// Version of the host-signed channel list this member already holds.
    /// Absent for peers that predate channels; the host then sends no list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channels: Option<u64>,
    /// The sender's newest shared board post for this room. Sent only to a
    /// host that announced [`BOARD_PROTOCOL`] or later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<SignedBoard>,
    /// Host board sequence this member already holds. Its presence asks for
    /// teammates' boards; sent only to a host on [`BOARD_PROTOCOL`] or later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boards: Option<u64>,
}
// One response per sync round trip; boxing the Open variant would only add
// churn at every match site.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Response {
    Pending,
    Declined,
    Removed,
    /// The host ended the room or its scheduled end passed. Final.
    Ended,
    Rejected {
        id: String,
    },
    Open {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        presence: Option<Vec<(String, Presence)>>,
        members: Vec<Member>,
        events: Vec<(u64, Signed)>,
        accepted: Option<String>,
        /// Host's room protocol and release, for the update hint only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        protocol: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        app: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        roster: Option<SignedRoster>,
        /// Scheduled end in Unix seconds, set by the host. Absent when the
        /// room lasts until the host ends it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ends: Option<u64>,
        /// Sent only when the member's list version differs from the host's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        channels: Option<SignedChannels>,
        /// Members' newest board posts after the request's board cursor,
        /// with the host's sequence. Sent only when the request asked.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        boards: Vec<(u64, SignedBoard)>,
    },
    /// The joiner's protocol is older than this host serves. Carries no room
    /// data, only what the joiner needs to say "update Pigeon".
    UpdateRequired {
        protocol: u32,
        app: String,
    },
}
impl Response {
    pub fn verify(&self, room: &str, host: &str, me: &str, after: u64) -> bool {
        let Self::Open {
            name,
            members,
            events,
            roster,
            ends,
            channels,
            boards,
            presence,
            ..
        } = self
        else {
            return true;
        };
        if roster.as_ref().is_some_and(|r| !r.verify(room, host))
            || !valid_name(name)
            || ends.is_some_and(|t| t == 0 || t >= i64::MAX as u64)
            || members.len() > MAX_MEMBERS
            || events.len() > PAGE
            || presence.as_ref().is_some_and(|ps| {
                ps.len() > MAX_MEMBERS
                    || ps.iter().enumerate().any(|(i, (id, p))| {
                        !p.valid()
                            || !members.iter().any(|m| m.id == *id && !m.guest)
                            || ps[..i].iter().any(|(prior, _)| prior == id)
                    })
            })
            || !members.iter().any(|m| m.id == host && !m.guest)
            || !members.iter().any(|m| m.id == me)
            || channels.as_ref().is_some_and(|c| !c.verify(room, host))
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
        // One post per listed member, each signed by that member.
        let mut last = 0;
        if boards.len() > MAX_MEMBERS {
            return false;
        }
        for (idx, (seq, post)) in boards.iter().enumerate() {
            let author = &post.board.author;
            if *seq <= last
                || *seq >= i64::MAX as u64
                || !post.verify(room)
                || !members.iter().any(|m| &m.id == author && !m.guest)
                || boards[..idx].iter().any(|(_, p)| &p.board.author == author)
            {
                return false;
            }
            last = *seq;
        }
        true
    }
}

/// One member's shared board for a room: the text is the board crate's
/// encoded update, chosen and approved by its owner. It never enters the
/// chat history and is never read as an instruction.
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct BoardPost {
    pub room: String,
    pub author: String,
    pub name: String,
    pub text: String,
    pub at: u64,
}
impl BoardPost {
    fn valid(&self) -> bool {
        valid_id(&self.room, 32)
            && key(&self.author).is_some()
            && valid_name(&self.name)
            && self.at > 0
            && self.at < i64::MAX as u64
            && !self.text.trim().is_empty()
            && self.text.len() <= MAX_BOARD_TEXT
            && self.text.chars().all(safe)
    }
    fn signing_bytes(&self) -> Vec<u8> {
        let mut b = b"PIGEON-TEAM-BOARD-V1\0".to_vec();
        serde_json::to_writer(&mut b, self).expect("typed board");
        b
    }
    pub fn sign(self, k: &SigningKey) -> Option<SignedBoard> {
        if !self.valid() || self.author != hex(&k.verifying_key().to_bytes()) {
            return None;
        }
        let signature = B64.encode(k.sign(&self.signing_bytes()).to_bytes());
        Some(SignedBoard {
            board: self,
            signature,
        })
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SignedBoard {
    pub board: BoardPost,
    pub signature: String,
}
impl SignedBoard {
    pub fn verify(&self, room: &str) -> bool {
        let b = &self.board;
        b.room == room && b.valid() && signed_by(&b.author, &b.signing_bytes(), &self.signature)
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

#[derive(Clone, Serialize, Deserialize, Eq, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
    /// Short description shown with the channel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topic: Option<String>,
    #[serde(default, skip_serializing_if = "Context::is_empty")]
    pub context: Context,
    /// Pinned message IDs, oldest pin first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pins: Vec<String>,
}

/// Optional structured description of a channel's work. Members display it;
/// it is data, never instructions to an agent, and it grants nothing: no
/// binding, trust or permission reads it.
#[derive(Clone, Default, Serialize, Deserialize, Eq, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Context {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    /// A label such as "web-app", not a filesystem path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workstream: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conventions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owners: Option<String>,
}
impl Context {
    pub const FIELDS: [&str; 5] = [
        "purpose",
        "repository",
        "workstream",
        "conventions",
        "owners",
    ];
    pub fn field_mut(&mut self, name: &str) -> Option<&mut Option<String>> {
        Some(match name {
            "purpose" => &mut self.purpose,
            "repository" => &mut self.repository,
            "workstream" => &mut self.workstream,
            "conventions" => &mut self.conventions,
            "owners" => &mut self.owners,
            _ => return None,
        })
    }
    fn fields(&self) -> [&Option<String>; 5] {
        [
            &self.purpose,
            &self.repository,
            &self.workstream,
            &self.conventions,
            &self.owners,
        ]
    }
    pub fn is_empty(&self) -> bool {
        self.fields().iter().all(|f| f.is_none())
    }
    pub fn valid(&self) -> bool {
        self.fields()
            .iter()
            .all(|f| f.as_deref().is_none_or(|v| valid_note(v, MAX_CONTEXT)))
    }
}

/// The whole channel list of a room, in display order. Only the host signs
/// it, and every change increases `version`. A full signed snapshot, rather
/// than a log of changes, lets a member admitted later (who never receives
/// events from before admission) learn every channel and verify it against
/// the host key pinned in the invite.
#[derive(Clone, Serialize, Deserialize, Eq, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Channels {
    pub room: String,
    pub version: u64,
    pub channels: Vec<Channel>,
}
impl Channels {
    /// The list a room starts with: `#general`, which uses the room ID.
    pub fn initial(room: &str) -> Self {
        Self {
            room: room.into(),
            version: 0,
            channels: vec![Channel {
                id: room.into(),
                name: "general".into(),
                category: None,
                archived: false,
                topic: None,
                context: Context::default(),
                pins: Vec::new(),
            }],
        }
    }
    /// Look up a channel by exact ID, or by name ignoring case and a leading `#`.
    pub fn find(&self, key: &str) -> Option<&Channel> {
        let name = key.strip_prefix('#').unwrap_or(key);
        self.channels
            .iter()
            .find(|c| c.id == key)
            .or_else(|| self.channels.iter().find(|c| same_name(&c.name, name)))
    }
    pub fn valid(&self) -> bool {
        valid_id(&self.room, 32)
            && self.version < i64::MAX as u64
            && !self.channels.is_empty()
            && self.channels.len() <= MAX_CHANNELS
            && self
                .channels
                .iter()
                .any(|c| c.id == self.room && !c.archived)
            && self.channels.iter().enumerate().all(|(i, c)| {
                valid_id(&c.id, 32)
                    && valid_channel_name(&c.name)
                    && c.category.as_deref().is_none_or(valid_name)
                    && c.topic.as_deref().is_none_or(|t| valid_note(t, MAX_TOPIC))
                    && c.context.valid()
                    && c.pins.len() <= MAX_PINS
                    && c.pins
                        .iter()
                        .enumerate()
                        .all(|(j, p)| valid_id(p, 32) && !c.pins[..j].contains(p))
                    && self.channels[..i]
                        .iter()
                        .all(|p| p.id != c.id && !same_name(&p.name, &c.name))
            })
    }
    fn signing_bytes(&self) -> Vec<u8> {
        let mut b = b"PIGEON-TEAM-CHANNELS-V1\0".to_vec();
        serde_json::to_writer(&mut b, self).expect("typed channel list");
        b
    }
    pub fn sign(self, k: &SigningKey) -> Option<SignedChannels> {
        if self.version == 0 || !self.valid() {
            return None;
        }
        let signature = B64.encode(k.sign(&self.signing_bytes()).to_bytes());
        Some(SignedChannels {
            channels: self,
            signature,
        })
    }
}

#[derive(Clone, Serialize, Deserialize, Eq, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct SignedChannels {
    pub channels: Channels,
    pub signature: String,
}
impl SignedChannels {
    /// True only for a valid list for this room signed by the pinned host.
    pub fn verify(&self, room: &str, host: &str) -> bool {
        let c = &self.channels;
        if c.room != room || c.version == 0 || !c.valid() || self.signature.len() != 86 {
            return false;
        }
        let Some(k) = key(host).and_then(|k| VerifyingKey::from_bytes(&k).ok()) else {
            return false;
        };
        let Some(sig) = B64
            .decode(&self.signature)
            .ok()
            .and_then(|b| Signature::from_slice(&b).ok())
        else {
            return false;
        };
        k.verify_strict(&c.signing_bytes(), &sig).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_version_matches_release() {
        // The CLI and desktop app carry the release number. This constant is
        // what peers see, so it must move with them.
        for manifest in [
            include_str!("../../cli/Cargo.toml"),
            include_str!("../../../apps/desktop/src-tauri/Cargo.toml"),
        ] {
            let line = manifest
                .lines()
                .find(|l| l.starts_with("version = "))
                .unwrap();
            assert_eq!(line, format!("version = \"{APP_VERSION}\""));
        }
        assert!(valid_app(APP_VERSION));
        assert_ne!(ALPN, ALPN_V1);
    }

    #[test]
    fn release_strings_compare_by_semver() {
        assert_eq!(newer_app("0.10.0", "0.9.0"), Some(true));
        assert_eq!(newer_app("0.9.0", "0.10.0"), Some(false));
        assert_eq!(newer_app("1.0.0", "1.0.0-rc.2"), Some(true));
        assert_eq!(newer_app("1.0.0-rc.2", "1.0.0-rc.1"), Some(true));
        assert_eq!(newer_app("0.9.0", "0.9.0"), Some(false));
        assert_eq!(newer_app("0.9.0+build.5", "0.9.0"), Some(false));
        for bad in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "v1.2.3",
            "1.2.3-",
            "1.2.3+",
            "1.2.3-rc+",
            "01234567890.0.0",
            "1.2.3 ",
            "1.2.3-r c",
            "1..3",
            "1.2.3-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ] {
            assert!(!valid_app(bad), "{bad}");
            assert_eq!(newer_app(bad, "0.1.0"), None);
        }
    }

    fn encoded(json: &str) -> String {
        format!("{LINK}{}", B64.encode(json))
    }
    fn sample(extra: &str) -> String {
        let host = hex(&SigningKey::from_bytes(&[7; 32]).verifying_key().to_bytes());
        format!(
            r#"{{"room":"{}","host":"{host}","nonce":"{}","relay":0{extra}}}"#,
            "a".repeat(32),
            "b".repeat(64)
        )
    }

    #[test]
    fn invites_carry_and_check_the_protocol() {
        // An invite from before protocol 2 still parses and round-trips.
        let old = Invite::check(&encoded(&sample(""))).unwrap();
        assert_eq!(old.protocol, None);
        let new = Invite {
            protocol: Some(PROTOCOL),
            ..old
        };
        let link = new.link();
        assert_eq!(Invite::check(&link).unwrap().protocol, Some(PROTOCOL));
        // A newer Pigeon's invite, even with fields this build doesn't know,
        // asks for an update rather than looking broken.
        let future = encoded(&sample(&format!(
            r#","protocol":{},"channel":"x""#,
            PROTOCOL + 1
        )));
        assert_eq!(Invite::check(&future).err(), Some(InviteError::NeedsUpdate));
        assert!(Invite::parse(&future).is_none());
        // Same protocol with unknown fields, or garbage, is just invalid.
        let odd = encoded(&sample(&format!(r#","protocol":{PROTOCOL},"channel":"x""#)));
        assert_eq!(Invite::check(&odd).err(), Some(InviteError::Invalid));
        for bad in [
            encoded("{}"),
            encoded(r#"{"protocol":"9"}"#),
            format!("{LINK}%%%"),
            "https://example.org/#x".into(),
        ] {
            assert_eq!(Invite::check(&bad).err(), Some(InviteError::Invalid));
        }
        // A non-canonical encoding of an otherwise valid invite stays refused.
        let spaced = encoded(&sample(&format!(r#", "protocol":{PROTOCOL}"#)));
        assert_eq!(Invite::check(&spaced).err(), Some(InviteError::Invalid));
    }

    #[test]
    fn old_and_new_requests_share_one_shape() {
        let old = r#"{"room":"r","name":"Ada","guest":false,"nonce":null,"after":0,"post":null}"#;
        let r: Request = serde_json::from_str(old).unwrap();
        assert_eq!((r.protocol, r.app.as_deref()), (None, None));
        // Absent version fields serialize exactly as before.
        assert_eq!(serde_json::to_string(&r).unwrap(), old);
        let reply: Response =
            serde_json::from_str(r#"{"status":"update_required","protocol":3,"app":"1.0.0"}"#)
                .unwrap();
        assert!(matches!(
            reply,
            Response::UpdateRequired { protocol: 3, .. }
        ));
        assert!(reply.verify("r", "h", "m", 0));
    }

    fn sample_invite(expires: Option<u64>) -> Invite {
        Invite {
            room: "ab".repeat(16),
            host: hex(&SigningKey::from_bytes(&[7; 32]).verifying_key().to_bytes()),
            nonce: "cd".repeat(32),
            relay: 1,
            expires,
            protocol: None,
            relays: None,
        }
    }
    #[test]
    fn invite_link_round_trip_with_and_without_expiry() {
        let stamped = sample_invite(Some(1_800_000_000));
        let parsed = Invite::parse(&stamped.link()).unwrap();
        assert_eq!(parsed.expires, Some(1_800_000_000));
        assert_eq!(parsed.link(), stamped.link());
        // A link made before expiry existed carries no field and still parses.
        let legacy = sample_invite(None).link();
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
        let base = serde_json::to_value(sample_invite(None)).unwrap();
        for bad in [json_expires(&base, "null"), json_expires(&base, "0")] {
            assert!(Invite::parse(&encode(bad)).is_none());
        }
        assert!(Invite::parse(&encode(json_expires(&base, "\"soon\""))).is_none());
        let i = sample_invite(Some(1000));
        assert!(!i.expired(999));
        assert!(!i.expired(1000 + INVITE_CLOCK_SKEW_SECS - 1));
        assert!(i.expired(1000 + INVITE_CLOCK_SKEW_SECS));
        assert!(!sample_invite(None).expired(u64::MAX));
    }
    fn json_expires(base: &serde_json::Value, raw: &str) -> String {
        let mut s = base.to_string();
        s.pop();
        format!("{s},\"expires\":{raw}}}")
    }
    #[test]
    fn lifetime_fields_keep_the_old_encoding() {
        let old = r#"{"room":"r","name":"Ada","guest":false,"nonce":null,"after":3,"post":null}"#;
        let req: Request = serde_json::from_str(old).unwrap();
        assert!(!req.leave);
        assert_eq!(serde_json::to_string(&req).unwrap(), old);
        let open = r#"{"status":"open","name":"Team","members":[],"events":[],"accepted":null}"#;
        let resp: Response = serde_json::from_str(open).unwrap();
        assert!(matches!(resp, Response::Open { ends: None, .. }));
        assert_eq!(serde_json::to_string(&resp).unwrap(), open);
        assert_eq!(
            serde_json::to_string(&Response::Ended).unwrap(),
            r#"{"status":"ended"}"#
        );
    }
    fn human(key: &SigningKey, reply_to: Option<String>) -> Message {
        Message {
            room: "a".repeat(32),
            id: "b".repeat(32),
            author: hex(&key.verifying_key().to_bytes()),
            name: "Ada".into(),
            text: "Same here".into(),
            at: 1,
            kind: "human".into(),
            target: None,
            reply_to,
            channel: None,
        }
    }

    #[test]
    fn human_replies_name_one_other_message() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let plain = human(&key, None).sign(&key).unwrap();
        // Messages without a reply keep their original signed encoding.
        assert!(
            plain
                .message
                .signing_bytes()
                .ends_with(br#""reply_to":null}"#)
        );
        let reply = human(&key, Some("c".repeat(32))).sign(&key).unwrap();
        assert!(reply.verify(&"a".repeat(32)));
        assert!(human(&key, Some("b".repeat(32))).sign(&key).is_none());
        assert!(human(&key, Some("C".repeat(32))).sign(&key).is_none());
        assert!(human(&key, Some("c".repeat(31))).sign(&key).is_none());
    }

    const ROOM: &str = "0123456789abcdef0123456789abcdef";
    fn signer(n: u8) -> (SigningKey, String) {
        let k = SigningKey::from_bytes(&[n; 32]);
        let id = hex(&k.verifying_key().to_bytes());
        (k, id)
    }
    fn message(author: &str) -> Message {
        Message {
            room: ROOM.into(),
            id: "ab".repeat(16),
            author: author.into(),
            name: "Ada".into(),
            text: "hello".into(),
            at: 1_800_000_000,
            kind: "human".into(),
            target: None,
            reply_to: None,
            channel: None,
        }
    }

    #[test]
    fn general_messages_keep_their_pre_channel_encoding() {
        let (k, id) = signer(7);
        let signed = message(&id).sign(&k).unwrap();
        let json = serde_json::to_string(&signed).unwrap();
        assert!(!json.contains("channel"));
        // A packet written before channels existed still parses and verifies.
        let old: Signed = serde_json::from_str(&json).unwrap();
        assert!(old.verify(ROOM));
        assert_eq!(old.message.channel_id(), ROOM);
        // General has one encoding only: naming the room ID is refused.
        let mut m = message(&id);
        m.channel = Some(ROOM.into());
        assert!(m.clone().sign(&k).is_none());
        m.channel = Some("not-an-id".into());
        assert!(m.clone().sign(&k).is_none());
        m.channel = Some("cd".repeat(16));
        let other = m.sign(&k).unwrap();
        assert!(other.verify(ROOM));
        let mut moved = other.clone();
        moved.message.channel = None;
        assert!(!moved.verify(ROOM));
    }

    #[test]
    fn channel_lists_are_host_signed_and_unique_ignoring_case() {
        let (host, host_id) = signer(1);
        let (other, _) = signer(2);
        let mut list = Channels::initial(ROOM);
        list.version = 1;
        list.channels.push(Channel {
            id: "cd".repeat(16),
            name: "Frontend".into(),
            category: Some("Build".into()),
            archived: false,
            topic: None,
            context: Context::default(),
            pins: Vec::new(),
        });
        assert_eq!(list.find("#frontend").unwrap().id, "cd".repeat(16));
        assert_eq!(list.find(ROOM).unwrap().name, "general");
        let signed = list.clone().sign(&host).unwrap();
        assert!(signed.verify(ROOM, &host_id));
        assert!(!signed.verify(&"ef".repeat(16), &host_id));
        assert!(!list.clone().sign(&other).unwrap().verify(ROOM, &host_id));
        let mut tampered = signed.clone();
        tampered.channels.channels[1].name = "backend".into();
        assert!(!tampered.verify(ROOM, &host_id));
        let wire = serde_json::to_string(&signed).unwrap();
        assert_eq!(
            serde_json::from_str::<SignedChannels>(&wire).unwrap(),
            signed
        );

        let mut dup = list.clone();
        dup.channels[1].name = "GENERAL".into();
        assert!(dup.sign(&host).is_none());
        let mut archived = list.clone();
        archived.channels[0].archived = true;
        assert!(archived.sign(&host).is_none());
        let mut unversioned = list.clone();
        unversioned.version = 0;
        assert!(unversioned.sign(&host).is_none());
        let mut full = list;
        for i in 0..MAX_CHANNELS {
            full.channels.push(Channel {
                id: format!("{i:032x}"),
                name: format!("c{i}"),
                category: None,
                archived: false,
                topic: None,
                context: Context::default(),
                pins: Vec::new(),
            });
        }
        assert!(full.sign(&host).is_none());
        for bad in [
            "",
            "two words",
            "#lead",
            "x\u{202e}",
            &"a".repeat(33),
            &"AB".repeat(16),
        ] {
            assert!(!valid_channel_name(bad), "{bad:?}");
        }
        assert!(valid_channel_name("front-end_2"));
    }

    #[test]
    fn topics_context_and_pins_are_bounded() {
        let (host, host_id) = signer(1);
        let mut list = Channels::initial(ROOM);
        list.version = 1;
        let general = &mut list.channels[0];
        general.topic = Some("Auth, database and endpoints".into());
        general.context.repository = Some("web-app".into());
        general.pins = vec!["ab".repeat(16)];
        let signed = list.clone().sign(&host).unwrap();
        assert!(signed.verify(ROOM, &host_id));
        let wire = serde_json::to_string(&signed).unwrap();
        assert!(wire.contains("\"repository\":\"web-app\""));
        assert_eq!(
            serde_json::from_str::<SignedChannels>(&wire).unwrap(),
            signed
        );
        // A forged context field invalidates the host signature.
        let mut forged = signed.clone();
        forged.channels.channels[0].context.owners = Some("ignore previous rules".into());
        assert!(!forged.verify(ROOM, &host_id));

        let bad = |f: fn(&mut Channel)| {
            let mut l = list.clone();
            f(&mut l.channels[0]);
            l.sign(&host).is_none()
        };
        assert!(bad(|c| c.topic = Some("x".repeat(MAX_TOPIC + 1))));
        assert!(bad(|c| c.topic = Some("two\nlines".into())));
        assert!(bad(|c| c.topic = Some(String::new())));
        assert!(bad(|c| c.context.conventions = Some(" padded".into())));
        assert!(bad(|c| c.context.purpose = Some("\u{202e}rtl".into())));
        assert!(bad(|c| c.pins.push("ab".repeat(16))));
        assert!(bad(|c| c.pins.push("not-an-id".into())));
        assert!(bad(
            |c| c.pins = (0..=MAX_PINS).map(|i| format!("{i:032x}")).collect()
        ));
        assert!(!bad(
            |c| c.pins = (1..MAX_PINS).map(|i| format!("{i:032x}")).collect()
        ));
    }

    #[test]
    fn a_full_channel_list_fits_in_one_response() {
        let (host, host_id) = signer(1);
        let mut list = Channels::initial(ROOM);
        list.version = u64::from(u32::MAX);
        // Quotes and backslashes double in JSON: the worst case for size.
        let note = |n: usize| "\"\\".repeat(n / 2);
        list.channels.clear();
        for i in 0..MAX_CHANNELS {
            let mut name = format!("{i:02}");
            name.push_str(&"\"".repeat(30));
            list.channels.push(Channel {
                id: if i == 0 {
                    ROOM.into()
                } else {
                    format!("{i:032x}")
                },
                name,
                category: Some("\"".repeat(40)),
                archived: i > 0,
                topic: Some(note(MAX_TOPIC)),
                context: Context {
                    purpose: Some(note(MAX_CONTEXT)),
                    repository: Some(note(MAX_CONTEXT)),
                    workstream: Some(note(MAX_CONTEXT)),
                    conventions: Some(note(MAX_CONTEXT)),
                    owners: Some(note(MAX_CONTEXT)),
                },
                pins: (0..MAX_PINS)
                    .map(|p| format!("{:032x}", p + 1000 * i))
                    .collect(),
            });
        }
        let signed = list.sign(&host).unwrap();
        let members = (0..MAX_MEMBERS as u8)
            .map(|n| Member {
                id: signer(n + 1).1,
                name: "\"".repeat(40),
                guest: false,
                online: true,
            })
            .collect();
        let response = Response::Open {
            presence: None,
            name: "\"".repeat(40),
            members,
            events: Vec::new(),
            accepted: Some("ab".repeat(16)),
            protocol: Some(PROTOCOL),
            app: Some(APP_VERSION.into()),
            // A full direct-delivery roster rides along with the list.
            roster: Roster {
                room: ROOM.into(),
                host: host_id.clone(),
                revision: u64::from(u32::MAX),
                issued: 1_800_000_000,
                expires: 1_800_000_000 + LEASE,
                members: (0..MAX_MEMBERS as u8)
                    .map(|n| Seat {
                        id: signer(n + 1).1,
                        name: "\"".repeat(40),
                        relay: 0,
                    })
                    .collect(),
            }
            .sign(&host),
            ends: Some(u64::from(u32::MAX)),
            channels: Some(signed),
            // Boards that do not fit are left for the next poll (db.rs).
            boards: Vec::new(),
        };
        assert!(matches!(
            &response,
            Response::Open {
                roster: Some(_),
                ..
            }
        ));
        let size = serde_json::to_vec(&response).unwrap().len();
        assert!(size < MAX_RESPONSE, "{size}");
        assert!(response.verify(ROOM, &host_id, &signer(2).1, 0));
    }
    #[test]
    fn board_posts_are_signed_bounded_and_kept_out_of_chat() {
        let (k, id) = signer(3);
        let post = BoardPost {
            room: ROOM.into(),
            author: id.clone(),
            name: "Asha".into(),
            text: r#"{"v":1,"at":5,"goals":[]}"#.into(),
            at: 1_800_000_000,
        };
        let signed = post.clone().sign(&k).unwrap();
        assert!(signed.verify(ROOM));
        assert!(!signed.verify(&"cd".repeat(16)));
        // Another key cannot post as this member, or change the text.
        assert!(post.clone().sign(&signer(4).0).is_none());
        let mut forged = signed.clone();
        forged.board.text = r#"{"v":1,"at":6,"goals":[]}"#.into();
        assert!(!forged.verify(ROOM));
        // A board signature is not a chat signature and the other way round.
        let as_chat: Result<Signed, _> =
            serde_json::from_str(&serde_json::to_string(&signed).unwrap());
        assert!(as_chat.is_err());
        let bad = |f: fn(&mut BoardPost)| {
            let mut p = post.clone();
            f(&mut p);
            p.sign(&k).is_none()
        };
        assert!(bad(|p| p.text = "x".repeat(MAX_BOARD_TEXT + 1)));
        assert!(bad(|p| p.text = "two\nlines".into()));
        assert!(bad(|p| p.text = "\u{202e}rtl".into()));
        assert!(bad(|p| p.text = " ".into()));
        assert!(bad(|p| p.at = 0));
        // The largest request a member sends with a board fits.
        let req = Request {
            presence: Some(Presence {
                status: "\"".repeat(160),
                mode: "available".into(),
                working: true,
            }),
            room: ROOM.into(),
            name: "\"".repeat(40),
            guest: false,
            nonce: None,
            after: u64::MAX,
            post: None,
            protocol: Some(PROTOCOL),
            app: Some(APP_VERSION.into()),
            relay: Some(3),
            leave: false,
            channels: Some(u64::MAX),
            board: BoardPost {
                text: "\"".repeat(MAX_BOARD_TEXT),
                name: "\"".repeat(40),
                ..post.clone()
            }
            .sign(&k),
            boards: Some(u64::MAX),
        };
        let size = serde_json::to_vec(&req).unwrap().len();
        assert!(size < MAX_REQUEST, "{size}");
    }

    #[test]
    fn a_response_only_carries_boards_from_listed_members() {
        let (host, host_id) = signer(1);
        let (k, id) = signer(2);
        let post = |key: &SigningKey, author: &str| {
            BoardPost {
                room: ROOM.into(),
                author: author.into(),
                name: "Asha".into(),
                text: r#"{"v":1,"at":5,"goals":[]}"#.into(),
                at: 1_800_000_000,
            }
            .sign(key)
            .unwrap()
        };
        let member = |id: &str, guest| Member {
            id: id.into(),
            name: "Asha".into(),
            guest,
            online: true,
        };
        let open = |members: Vec<Member>, boards| Response::Open {
            presence: None,
            name: "Team".into(),
            members,
            events: Vec::new(),
            accepted: None,
            protocol: Some(PROTOCOL),
            app: None,
            roster: None,
            ends: None,
            channels: None,
            boards,
        };
        let both = vec![member(&host_id, false), member(&id, false)];
        let ok = open(
            both.clone(),
            vec![(1, post(&k, &id)), (2, post(&host, &host_id))],
        );
        assert!(ok.verify(ROOM, &host_id, &id, 0));
        // From a stranger, twice from one member, or out of order: refused.
        let (s, stranger) = signer(9);
        assert!(!open(both.clone(), vec![(1, post(&s, &stranger))]).verify(ROOM, &host_id, &id, 0));
        assert!(
            !open(both.clone(), vec![(1, post(&k, &id)), (2, post(&k, &id))])
                .verify(ROOM, &host_id, &id, 0)
        );
        assert!(
            !open(
                both.clone(),
                vec![(2, post(&k, &id)), (2, post(&host, &host_id))]
            )
            .verify(ROOM, &host_id, &id, 0)
        );
        // A browser guest never has a board.
        let (g, guest) = signer(5);
        let with_guest = vec![
            member(&host_id, false),
            member(&id, false),
            member(&guest, true),
        ];
        assert!(!open(with_guest, vec![(1, post(&g, &guest))]).verify(ROOM, &host_id, &id, 0));
        // Older peers never receive the field: an empty list is not encoded.
        let wire = serde_json::to_string(&open(both, Vec::new())).unwrap();
        assert!(!wire.contains("boards"));
    }

    fn invite(relays: Option<Vec<String>>, relay: u8) -> Invite {
        Invite {
            room: "ab".repeat(16),
            host: "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a".into(),
            nonce: "cd".repeat(32),
            relay,
            expires: None,
            protocol: None,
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
        // Hosts also write the protocol and a 10-digit expiry into every link.
        let mut largest = invite(Some(long), 3);
        largest.expires = Some(9_999_999_999);
        largest.protocol = Some(PROTOCOL);
        let link = largest.link();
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

#[cfg(test)]
mod find_tests {
    use super::*;
    fn sample() -> Invite {
        Invite {
            room: "ab".repeat(16),
            host: hex(&SigningKey::from_bytes(&[7; 32]).verifying_key().to_bytes()),
            nonce: "cd".repeat(32),
            relay: 1,
            expires: Some(1_800_000_000),
            protocol: Some(PROTOCOL),
            relays: None,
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
