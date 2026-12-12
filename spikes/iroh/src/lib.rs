//! Disposable human pair. Loopback by default; explicitly configured Iroh
//! relay only on opt-in. No discovery, agents, file sharing or remote operations.
#![cfg(any(unix, windows))]
#![forbid(unsafe_code)]

mod chat;
mod pair;

pub use chat::{Chat, Delivery, MAX_MESSAGE_BYTES, MAX_MESSAGE_LINES, valid_message};
use iroh::{
    Endpoint as IrohEndpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr,
    endpoint::{Connection, IncomingAddr, PortmapperConfig, presets},
};
pub use pair::{CodeSession, Guest, Pending, Session};
use pigeon_core::{Id, Key, Room, SigningKey};
use pigeon_store::{Roster, Store};
use std::{
    fmt,
    net::{Ipv4Addr, SocketAddr},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tempfile::TempDir;
use tokio::time::timeout;
use zeroize::Zeroizing;

// Do not negotiate the old temporary-file receipt contract. Either side of
// this disposable profile may use a volatile store. No protocol fallback.
const JOIN: &[u8] = b"pigeon/session-pair/admit/3";
const CHAT: &[u8] = b"pigeon/session-pair/message/3";
const CHANNEL: Id = [0x43; 16];
const SESSION_SECS: u64 = pigeon_store::PAIR_WINDOW;
const IO: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Expired,
    Closed,
    Full,
    Denied,
    Invalid,
    Storage,
    Offline,
    Timeout,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Expired => "Room or invitation expired. Start a new room.",
            Self::Closed => "Local session closed.",
            Self::Full => "Queue or room full. Check pending messages before continuing.",
            Self::Denied => "Approval or identity verification failed. Check both pins.",
            Self::Invalid => "Invalid input or private invitation file.",
            Self::Storage => "Could not verify local storage. Stop and start a new room.",
            Self::Offline => "Peer unavailable. Check the other terminal.",
            Self::Timeout => "Timed out waiting for the other terminal.",
        })
    }
}
impl std::error::Error for Error {}
impl From<pigeon_store::Error> for Error {
    fn from(reason: pigeon_store::Error) -> Self {
        match reason {
            pigeon_store::Error::Capacity => Self::Full,
            pigeon_store::Error::Unavailable => Self::Denied,
            _ => Self::Storage,
        }
    }
}
impl From<pigeon_admission::Error> for Error {
    fn from(reason: pigeon_admission::Error) -> Self {
        match reason {
            pigeon_admission::Error::Stale => Self::Expired,
            _ => Self::Denied,
        }
    }
}
type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
thread_local! { static OFFSET: std::cell::Cell<u64> = const {std::cell::Cell::new(0)}; }
fn now() -> Result<u64> {
    #[cfg(test)]
    let offset = OFFSET.get();
    #[cfg(not(test))]
    let offset = 0;

    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|t| t.as_secs().checked_add(offset))
        .ok_or(Error::Expired)
}
fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| Error::Closed)?;
    Ok(bytes)
}
fn hex(key: &Key) -> String {
    key.iter().map(|v| format!("{v:02x}")).collect()
}
async fn bounded<T>(period: Duration, future: impl Future<Output = Result<T>>) -> Result<T> {
    timeout(period, future).await.map_err(|_| Error::Timeout)?
}

/// Installed by the trusted native launcher, never read from an invitation.
/// No alternate server, transport or public address discovery on failure.
#[derive(Clone)]
pub struct RelayRoute {
    url: iroh::RelayUrl,
    #[cfg(test)]
    roots: iroh_relay::tls::CaTlsConfig,
}
impl RelayRoute {
    pub fn parse(origin: &str) -> Result<Self> {
        if origin.len() > 268
            || !origin.strip_prefix("https://").is_some_and(|authority| {
                authority.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b':')
                })
            })
        {
            return Err(Error::Invalid);
        }
        let url = origin
            .parse::<iroh::RelayUrl>()
            .map_err(|_| Error::Invalid)?;
        let host = url.domain().ok_or(Error::Invalid)?;
        if url.origin().ascii_serialization() != origin
            || url.port() == Some(0)
            || host.len() > 253
            || !host.contains('.')
            || host.ends_with(".localhost")
            || host.split('.').any(|s| {
                s.is_empty()
                    || s.len() > 63
                    || s.starts_with('-')
                    || s.ends_with('-')
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
        {
            return Err(Error::Invalid);
        }
        Ok(Self {
            url,
            #[cfg(test)]
            roots: Default::default(),
        })
    }
}

#[derive(Clone)]
struct Endpoint {
    inner: IrohEndpoint,
    route: Option<RelayRoute>,
}
impl std::ops::Deref for Endpoint {
    type Target = IrohEndpoint;
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

struct Device {
    ep: Endpoint,
    key: SigningKey,
    member: Id,
    port: u16,
}
impl Device {
    async fn new() -> Result<Self> {
        Self::open(None).await
    }
    async fn open(route: Option<RelayRoute>) -> Result<Self> {
        let builder = IrohEndpoint::builder(presets::Minimal)
            .clear_address_lookup()
            .relay_mode(RelayMode::Disabled)
            .portmapper_config(PortmapperConfig::Disabled)
            .clear_ip_transports()
            .alpns(vec![JOIN.to_vec(), CHAT.to_vec()]);
        let builder = if let Some(r) = &route {
            #[cfg(test)]
            let builder = builder.ca_tls_config(r.roots.clone());
            builder
                .min_relay_protocol_version(iroh::RelayProtocolVersion::V3)
                .relay_mode(RelayMode::Custom(
                    iroh_relay::RelayConfig::new(r.url.clone(), None).into(),
                ))
        } else {
            builder
                .bind_addr((Ipv4Addr::LOCALHOST, 0))
                .map_err(|_| Error::Offline)?
        };
        let inner = builder.bind().await.map_err(|_| Error::Offline)?;
        let port = match (inner.bound_sockets().as_slice(), &route) {
            ([], Some(_)) => {
                timeout(Duration::from_secs(10), inner.online())
                    .await
                    .map_err(|_| Error::Timeout)?;
                0 // signed sentinel, never an IP destination
            }
            ([socket], None) if socket.ip() == Ipv4Addr::LOCALHOST && socket.port() >= 1024 => {
                socket.port()
            }
            _ => return Err(Error::Offline),
        };
        let ep = Endpoint { inner, route };
        let mut seed = Zeroizing::new([0; 32]);
        getrandom::fill(&mut *seed).map_err(|_| Error::Closed)?;
        Ok(Self {
            ep,
            key: SigningKey::from_bytes(&seed),
            member: random()?,
            port,
        })
    }
    fn device(&self) -> Key {
        *self.ep.id().as_bytes()
    }
}

#[derive(Clone, Copy)]
struct Peer {
    endpoint: Key,
    member: Id,
    port: u16,
}
impl Peer {
    async fn dial(self, ep: &Endpoint, protocol: &[u8]) -> Result<Connection> {
        let transport = match (&ep.route, self.port) {
            (None, port @ 1024..) => {
                TransportAddr::Ip(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
            }
            (Some(r), 0) => TransportAddr::Relay(r.url.clone()),
            _ => return Err(Error::Denied),
        };
        let id = EndpointId::from_bytes(&self.endpoint).map_err(|_| Error::Denied)?;
        let dest = EndpointAddr::from_parts(id, [transport]);
        let conn = ep
            .connect(dest, protocol)
            .await
            .map_err(|_| Error::Offline)?;
        if conn.remote_id() != id || conn.alpn() != protocol {
            return Err(Error::Denied);
        }
        Ok(conn)
    }
}

async fn accept(ep: &Endpoint, protocol: &[u8]) -> Result<(Connection, u16)> {
    let incoming = ep.accept().await.ok_or(Error::Closed)?;
    let (port, remote) = match (incoming.remote_addr(), &ep.route) {
        (IncomingAddr::Ip(addr), None)
            if addr.ip() == Ipv4Addr::LOCALHOST && addr.port() >= 1024 =>
        {
            (addr.port(), None)
        }
        (IncomingAddr::Relay { url, endpoint_id }, Some(r)) if url == r.url => {
            (0, Some(endpoint_id))
        }
        _ => return Err(Error::Denied),
    };
    let conn = timeout(IO, incoming)
        .await
        .map_err(|_| Error::Timeout)?
        .map_err(|_| Error::Offline)?;
    if conn.alpn() != protocol || remote.is_some_and(|id| conn.remote_id() != id) {
        return Err(Error::Denied);
    }
    Ok((conn, port))
}

// Never create an invitation file or chat database for a pasted-code
// session. File handoff remains a separate audited Unix-only path.
struct Scratch {
    db: Store,
    dir: Option<TempDir>,
    expires: u64,
    deadline: tokio::time::Instant,
}
impl Scratch {
    fn create(roster: &Roster, file_handoff: bool) -> Result<Self> {
        let (mut db, dir) = if file_handoff {
            #[cfg(not(unix))]
            return Err(Error::Storage);
            #[cfg(unix)]
            {
                let dir = tempfile::tempdir().map_err(|_| Error::Storage)?;
                (Store::open(&dir.path().join("data"))?, Some(dir))
            }
        } else {
            (Store::ephemeral()?, None)
        };
        let room = roster.room();
        db.create_room(room.room_id, "Local pair", room.expires_at, now()?)?;
        db.add_channel(room.room_id, CHANNEL, "general", now()?)?;
        db.install_roster(roster, now()?)?;
        Ok(Self {
            db,
            dir,
            expires: room.expires_at,
            deadline: Self::until(room.expires_at, now()?)?,
        })
    }
}

// The actor and inbox share one connection, never a named SQLite memory
// URI. Acquire only for one synchronous store operation, never across await.
#[derive(Clone)]
struct Shared(Arc<std::sync::Mutex<Scratch>>);
impl Shared {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Scratch>> {
        self.0.lock().map_err(|_| Error::Storage)
    }
}

#[cfg(test)]
mod tests;
