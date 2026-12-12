//! The CLI exposes a private file path. Desktop uses a one-shot code which
//! never travels in argv, logs, URIs, terminal input or the guest's proof.
use super::*;
use ed25519_dalek::{Signature, Signer, VerifyingKey};
use pigeon_admission::{Invite, OwnerAdmission};
use pigeon_net::Link;
#[cfg(unix)]
use rustix::fs::{Mode, OFlags, open};
#[cfg(unix)]
use std::{fs::File, io::Write, os::unix::fs::MetadataExt, path::Path};
use std::{io::Read, path::PathBuf};
use tempfile::NamedTempFile;
use tokio::{sync::oneshot, task::JoinHandle};

const MAGIC: &[u8; 8] = b"PGLOCAL1";
const PROOF: usize = 16 + 32 + 64;
const INVITE_SECS: u64 = 120;
const REVIEW: Duration = Duration::from_secs(20);

#[cfg(unix)]
fn open_private_limited(path: &Path, limit: u64) -> Result<File> {
    if !path.is_absolute() {
        return Err(Error::Invalid);
    }
    let fd = open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
    )
    .map_err(|_| Error::Invalid)?;
    let file = File::from(fd);
    let meta = file.metadata().map_err(|_| Error::Storage)?;
    if !meta.is_file()
        || meta.nlink() != 1
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o7777 != 0o600
        || meta.len() > limit
    {
        return Err(Error::Invalid);
    }
    Ok(file)
}
#[cfg(unix)]
fn open_private(path: &Path) -> Result<File> {
    open_private_limited(path, 512)
}
#[cfg(unix)]
fn offer(dir: &TempDir, room: Room, port: u16, invite: &Invite) -> Result<NamedTempFile> {
    let mut file = NamedTempFile::new_in(dir.path()).map_err(|_| Error::Storage)?;
    open_private(file.path())?;
    let secret = invite.expose();
    for bytes in [
        MAGIC.as_slice(),
        &room.owner_key,
        &room.owner_id,
        &room.expires_at.to_be_bytes(),
        &port.to_be_bytes(),
        secret.as_bytes(),
    ] {
        file.write_all(bytes).map_err(|_| Error::Storage)?;
    }
    file.flush().map_err(|_| Error::Storage)?;
    Ok(file)
}
fn field<const N: usize>(file: &mut impl Read) -> Result<[u8; N]> {
    let mut bytes = [0; N];
    file.read_exact(&mut bytes).map_err(|_| Error::Invalid)?;
    Ok(bytes)
}
#[cfg(unix)]
pub(super) fn read(path: &Path, pin: &str) -> Result<(Room, Peer, Invite)> {
    parse(open_private(path)?, pin)
}
fn parse(mut file: impl Read, pin: &str) -> Result<(Room, Peer, Invite)> {
    if &field(&mut file)? != MAGIC {
        return Err(Error::Invalid);
    }
    let owner_key = field(&mut file)?;
    if pin != hex(&owner_key) {
        return Err(Error::Denied);
    }
    let owner_id = field(&mut file)?;
    let expires_at = u64::from_be_bytes(field(&mut file)?);
    let port = u16::from_be_bytes(field(&mut file)?);
    let mut text = Zeroizing::new(String::with_capacity(513));
    file.take(513)
        .read_to_string(&mut text)
        .map_err(|_| Error::Invalid)?;
    let invite = Invite::decode(&text)?;
    let now = now()?;
    let (room_id, endpoint) = invite.preview(owner_key, now)?;
    if expires_at <= now || expires_at - now > SESSION_SECS {
        return Err(Error::Expired);
    }
    Ok((
        Room {
            room_id,
            owner_id,
            owner_key,
            expires_at,
            epoch: 1,
        },
        Peer {
            member: owner_id,
            endpoint,
            port,
        },
        invite,
    ))
}

// The CLI envelope has file permissions as its local boundary. A pasted
// code must also authenticate the routing port and every metadata byte
// against the independent pin before a guest can initiate a dial.
const DOMAIN: &[u8; 8] = b"PGCODE02";
const MAX_CODE: usize = 1024;
const RELAY_DOMAIN: &[u8; 8] = b"PGREL002";

// A route never comes from the code or the webview. Bind the signature to
// the independently configured relay, and separate it from local invitations.
fn signed_data(bytes: &[u8], route: Option<&RelayRoute>) -> Zeroizing<Vec<u8>> {
    let mut msg = Zeroizing::new(bytes.to_vec());
    if let Some(route) = route {
        msg.push(0);
        msg.extend_from_slice(route.url.as_str().as_bytes());
    }
    msg
}
fn encode_code(
    room: Room,
    port: u16,
    invite: &Invite,
    key: &SigningKey,
    route: Option<&RelayRoute>,
) -> Result<Zeroizing<String>> {
    let text = invite.expose();
    let mut bytes = Zeroizing::new(Vec::with_capacity(MAX_CODE / 2));
    for part in [
        if route.is_some() {
            RELAY_DOMAIN.as_slice()
        } else {
            DOMAIN.as_slice()
        },
        MAGIC,
        &room.owner_key,
        &room.owner_id,
        &room.expires_at.to_be_bytes(),
        &port.to_be_bytes(),
        text.as_bytes(),
    ] {
        if bytes.len() + part.len() + 64 > MAX_CODE / 2 {
            return Err(Error::Invalid);
        }
        bytes.extend_from_slice(part);
    }
    let signature = key.sign(&signed_data(&bytes, route));
    bytes.extend_from_slice(&signature.to_bytes());
    Ok(Zeroizing::new(base16ct::lower::encode_string(&bytes)))
}
pub(super) fn decode_code(
    code: &str,
    pin: &str,
    route: Option<&RelayRoute>,
) -> Result<(Room, Peer, Invite)> {
    if code.len() > MAX_CODE || code.len() < 2 * (DOMAIN.len() + 64) || pin.len() != 64 {
        return Err(Error::Invalid);
    }
    let mut owner = [0; 32];
    base16ct::lower::decode(pin, &mut owner).map_err(|_| Error::Invalid)?;
    let trusted = VerifyingKey::from_bytes(&owner).map_err(|_| Error::Denied)?;
    if trusted.is_weak() {
        return Err(Error::Denied);
    }
    let mut buf = Zeroizing::new([0; MAX_CODE / 2]);
    let bytes = base16ct::lower::decode(code, &mut buf[..]).map_err(|_| Error::Invalid)?;
    let (signed, sig) = bytes.split_at(bytes.len() - 64);
    let domain = if route.is_some() {
        RELAY_DOMAIN
    } else {
        DOMAIN
    };
    let payload = signed.strip_prefix(domain).ok_or(Error::Invalid)?;
    let signature = Signature::from_slice(sig).map_err(|_| Error::Invalid)?;
    trusted
        .verify_strict(&signed_data(signed, route), &signature)
        .map_err(|_| Error::Denied)?;
    let parsed = parse(payload, pin)?;
    if !matches!((route, parsed.1.port), (Some(_), 0) | (None, 1024..)) {
        return Err(Error::Denied);
    }
    Ok(parsed)
}

struct Worker(JoinHandle<Result<Chat>>);
impl Drop for Worker {
    fn drop(&mut self) {
        self.0.abort();
    }
}
impl Worker {
    async fn finish(&mut self) -> Result<Chat> {
        (&mut self.0).await.map_err(|_| Error::Closed)?
    }
}
struct Ready<T> {
    handoff: T,
    pin: String,
}
struct Candidate {
    pin: String,
    decision: oneshot::Sender<bool>,
}
pub struct Session<T = PathBuf> {
    ready: Ready<T>,
    worker: Worker,
    candidate: oneshot::Receiver<Candidate>,
}
pub struct Pending {
    worker: Worker,
    candidate: Candidate,
}
/// No filesystem invite is created for this session. One explicit copy only.
pub type CodeSession = Session<Option<Zeroizing<String>>>;
impl Session {
    #[cfg(unix)]
    pub async fn host() -> Result<Self> {
        Self::start(None, true, |dir, room, port, invite, _, _| {
            let file = offer(dir.ok_or(Error::Storage)?, room, port, invite)?;
            Ok((file.path().to_owned(), Some(file)))
        })
        .await
    }
    #[cfg(unix)]
    pub fn invite_path(&self) -> &Path {
        &self.ready.handoff
    }
    pub async fn host_code() -> Result<CodeSession> {
        Self::code(None).await
    }
    pub async fn host_relay(route: RelayRoute) -> Result<CodeSession> {
        Self::code(Some(route)).await
    }
    #[cfg(unix)]
    pub async fn host_relay_file(route: RelayRoute) -> Result<Self> {
        Self::start(Some(route), true, |dir, room, port, invite, key, route| {
            let mut file = NamedTempFile::new_in(dir.ok_or(Error::Storage)?.path())
                .map_err(|_| Error::Storage)?;
            open_private(file.path())?;
            let code = encode_code(room, port, invite, key, route)?;
            file.write_all(code.as_bytes())
                .map_err(|_| Error::Storage)?;
            file.flush().map_err(|_| Error::Storage)?;
            Ok((file.path().to_owned(), Some(file)))
        })
        .await
    }
    async fn code(route: Option<RelayRoute>) -> Result<CodeSession> {
        CodeSession::start(route, false, |_, room, port, invite, key, route| {
            Ok((Some(encode_code(room, port, invite, key, route)?), None))
        })
        .await
    }
}
impl CodeSession {
    /// Return only to an explicit local copy action. Never log the returned
    /// buffer (including via Debug), include it in snapshots or persist it.
    pub fn invite_code(&mut self) -> Result<Zeroizing<String>> {
        if self.worker.0.is_finished() {
            return Err(Error::Closed);
        }
        self.ready.handoff.take().ok_or(Error::Closed)
    }
}
type Handoff<T> = fn(
    Option<&TempDir>,
    Room,
    u16,
    &Invite,
    &SigningKey,
    Option<&RelayRoute>,
) -> Result<(T, Option<NamedTempFile>)>;
impl<T: Send + 'static> Session<T> {
    async fn start(
        route: Option<RelayRoute>,
        file_handoff: bool,
        handoff: Handoff<T>,
    ) -> Result<Self> {
        let (tx, ready) = oneshot::channel();
        let (request, candidate) = oneshot::channel();
        let budget = Duration::from_secs(if route.is_some() { 15 } else { 5 });
        let mut worker = Worker(tokio::spawn(host(
            tx,
            request,
            handoff,
            route,
            file_handoff,
        )));
        match timeout(budget, ready).await.map_err(|_| Error::Timeout)? {
            Ok(ready) => Ok(Self {
                ready,
                worker,
                candidate,
            }),
            Err(_) => Err(worker.finish().await.err().unwrap_or(Error::Closed)),
        }
    }
    pub fn pin(&self) -> String {
        self.ready.pin.clone()
    }
    pub async fn review(mut self) -> Result<Pending> {
        match self.candidate.await {
            Ok(candidate) => Ok(Pending {
                worker: self.worker,
                candidate,
            }),
            Err(_) => Err(self.worker.finish().await.err().unwrap_or(Error::Closed)),
        }
    }
}
impl Pending {
    pub fn pin(&self) -> String {
        self.candidate.pin.clone()
    }
    pub async fn approve(mut self, expected_guest_pin: &str) -> Result<Chat> {
        let ok = self.candidate.pin == expected_guest_pin;
        let _ = self.candidate.decision.send(ok);
        self.worker.finish().await
    }
    pub async fn decline(mut self) -> Result<()> {
        let _ = self.candidate.decision.send(false);
        match self.worker.finish().await {
            Err(Error::Denied) => Ok(()),
            Err(error) => Err(error),
            Ok(_) => Err(Error::Closed),
        }
    }
}
async fn host<T>(
    ready: oneshot::Sender<Ready<T>>,
    request: oneshot::Sender<Candidate>,
    handoff: Handoff<T>,
    route: Option<RelayRoute>,
    file_handoff: bool,
) -> Result<Chat> {
    let device = Device::open(route).await?;
    let start = now()?;
    let room = Room {
        room_id: random()?,
        owner_id: device.member,
        owner_key: device.key.verifying_key().to_bytes(),
        epoch: 1,
        expires_at: start.checked_add(SESSION_SECS).ok_or(Error::Expired)?,
    };
    let initial = Roster::new(room, device.device(), &device.key, start)?;
    let mut data = Scratch::create(&initial, file_handoff)?;
    let mut guard = OwnerAdmission::open(&mut data.db, room, device.device(), &device.key, now()?)?;
    let invite = guard.mint(now()?, start + INVITE_SECS)?;
    let (handoff, file) = handoff(
        data.dir.as_ref(),
        room,
        device.port,
        &invite,
        &device.key,
        device.ep.route.as_ref(),
    )?;
    ready
        .send(Ready {
            handoff,
            pin: hex(&room.owner_key),
        })
        .map_err(|_| Error::Closed)?;
    // Only a valid, reviewed claim consumes the invitation. A busy or
    // misconfigured local client should not prevent the intended guest
    // from connecting, but never grant an unbounded handshake budget.
    let (conn, port, mut send, review) = bounded(Duration::from_secs(INVITE_SECS), async {
        for _ in 0..8 {
            let (conn, port) = match accept(&device.ep, JOIN).await {
                Ok(c) => c,
                Err(Error::Closed) => return Err(Error::Closed),
                Err(_) => continue,
            };
            let claim = bounded(IO, async {
                let (send, mut recv) = conn.accept_bi().await.map_err(|_| Error::Offline)?;
                let bytes = recv.read_to_end(PROOF).await.map_err(|_| Error::Denied)?;
                if bytes.len() != PROOF {
                    return Err(Error::Denied);
                }
                let review = guard.review(
                    &invite,
                    *conn.remote_id().as_bytes(),
                    bytes[..16].try_into().map_err(|_| Error::Denied)?,
                    bytes[16..48].try_into().map_err(|_| Error::Denied)?,
                    bytes[48..].try_into().map_err(|_| Error::Denied)?,
                    now()?,
                )?;
                Ok((send, review))
            })
            .await;
            match claim {
                Ok((send, review)) => return Ok((conn, port, send, review)),
                Err(Error::Expired) => return Err(Error::Expired),
                Err(_) => conn.close(1u32.into(), b""),
            }
        }
        Err(Error::Denied)
    })
    .await?;
    let endpoint = *conn.remote_id().as_bytes();
    let member = review.applicant().member;
    drop(file);
    drop(invite);
    let (decision, answer) = oneshot::channel();
    request
        .send(Candidate {
            pin: hex(&endpoint),
            decision,
        })
        .map_err(|_| Error::Closed)?;
    let accepted = matches!(timeout(REVIEW, answer).await, Ok(Ok(true)));
    let response = if accepted {
        guard.approve(review, now()?)?.encode()
    } else {
        guard.decline(review, now()?)?;
        vec![0]
    };
    drop(guard);
    bounded(IO, async {
        send.write_all(&response)
            .await
            .map_err(|_| Error::Offline)?;
        send.finish().map_err(|_| Error::Offline)?;
        // Keep the response alive until the other side reads and closes.
        conn.closed().await;
        Ok(())
    })
    .await?;
    if !accepted {
        return Err(Error::Denied);
    }
    Chat::start(
        device,
        Peer {
            endpoint,
            member,
            port,
        },
        room,
        data,
    )
}

pub struct Guest(Device);
impl Guest {
    pub async fn new() -> Result<Self> {
        bounded(IO, Device::new()).await.map(Self)
    }
    pub async fn new_relay(route: RelayRoute) -> Result<Self> {
        bounded(Duration::from_secs(15), Device::open(Some(route)))
            .await
            .map(Self)
    }
    pub fn pin(&self) -> String {
        hex(&self.0.device())
    }
    #[cfg(unix)]
    pub async fn join(self, file: &Path, owner_pin: &str) -> Result<Chat> {
        if self.0.ep.route.is_some() {
            let mut code = Zeroizing::new(String::new());
            open_private_limited(file, MAX_CODE as u64 + 2)?
                .take(MAX_CODE as u64 + 2)
                .read_to_string(&mut code)
                .map_err(|_| Error::Invalid)?;
            let line = code
                .strip_suffix("\r\n")
                .or_else(|| code.strip_suffix('\n'))
                .unwrap_or(&code);
            let verified = decode_code(line, owner_pin, self.0.ep.route.as_ref())?;
            return self.connect(verified, true).await;
        }
        self.connect(read(file, owner_pin)?, true).await
    }
    pub async fn join_code(self, code: &str, owner_pin: &str) -> Result<Chat> {
        let verified = decode_code(code, owner_pin, self.0.ep.route.as_ref())?;
        self.connect(verified, false).await
    }
    async fn connect(
        self,
        (room, peer, invite): (Room, Peer, Invite),
        file_handoff: bool,
    ) -> Result<Chat> {
        let device = self.0;
        let conn = bounded(IO, peer.dial(&device.ep, JOIN)).await?;
        let response = bounded(REVIEW + IO + IO, async {
            let (mut send, mut recv) = conn.open_bi().await.map_err(|_| Error::Offline)?;
            let claim = invite.proof(device.member, device.device(), &device.key);
            for bytes in [
                device.member.as_slice(),
                device.key.verifying_key().as_bytes(),
                &claim,
            ] {
                send.write_all(bytes).await.map_err(|_| Error::Offline)?;
            }
            send.finish().map_err(|_| Error::Offline)?;
            recv.read_to_end(4096).await.map_err(|_| Error::Offline)
        })
        .await?;
        conn.close(0u32.into(), b"");
        if response == [0] {
            let _ = timeout(IO, device.ep.close()).await;
            return Err(Error::Denied);
        }
        let roster = Roster::decode(&response, room, now()?).map_err(|_| Error::Denied)?;
        if roster.room().epoch != room.epoch || roster.members().len() != 2 {
            return Err(Error::Denied);
        }
        let link = Link {
            local: device.device(),
            remote: peer.endpoint,
            room_id: room.room_id,
            channel_id: CHANNEL,
        };
        link.admit(now()?, |_| {
            chat::view(&roster, &room, device.member, peer.member)
        })
        .map_err(|_| Error::Denied)?;
        if !roster.members().iter().any(|m| {
            m.member == device.member && m.signing == device.key.verifying_key().to_bytes()
        }) {
            return Err(Error::Denied);
        }
        Chat::start(device, peer, room, Scratch::create(&roster, file_handoff)?)
    }
}

#[test]
fn code_requires_live_invite_and_owner_pin() {
    let key = SigningKey::from_bytes(&[3; 32]);
    let endpoint = SigningKey::from_bytes(&[4; 32]).verifying_key().to_bytes();
    let t = now().unwrap();
    let room = Room {
        room_id: [5; 16],
        owner_id: [6; 16],
        owner_key: key.verifying_key().to_bytes(),
        epoch: 1,
        expires_at: t + SESSION_SECS,
    };
    let mut guard = pigeon_admission::Guard::new(room, endpoint).unwrap();
    let pin = hex(&room.owner_key);
    let expired = guard.mint(&key, t - 200, t - 80).unwrap();
    let stale = encode_code(room, 8080, &expired, &key, None).unwrap();
    assert!(matches!(
        decode_code(&stale, &pin, None),
        Err(Error::Expired)
    ));
    let fresh = guard.mint(&key, t, t + INVITE_SECS).unwrap();
    let code = encode_code(room, 8080, &fresh, &key, None).unwrap();
    let (parsed, peer, _) = decode_code(&code, &pin, None).unwrap();
    assert_eq!(parsed.room_id, room.room_id);
    assert_eq!(peer.endpoint, endpoint);
    assert_eq!(peer.port, 8080);
    assert!(decode_code(&code, &hex(&endpoint), None).is_err());
    for prefix in 0..code.len() {
        assert!(decode_code(&code[..prefix], &pin, None).is_err());
    }
}
