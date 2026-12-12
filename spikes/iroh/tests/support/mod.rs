//! Two independent test processes. Only initial pin/invite delivery uses a
//! private pipe. No private keys, SQLite handles or review decisions are shared.
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayMode, TransportAddr,
    endpoint::{Connection, presets},
};
use pigeon_admission::{Applicant, Invite, OwnerAdmission};
use pigeon_core::{Event, Id, Room, SigningKey};
use pigeon_net::{ACK_LEN, Link, MAX_FRAME, Roster as View, ingress::Ingress};
use pigeon_store::{Receipt, Roster, Store};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, SocketAddr},
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::time::timeout;
use zeroize::Zeroizing;

const CHILD: &str = "PIGEON_FIXTURE_GUEST";
const JOIN: &[u8] = b"pigeon/lab/join/1";
const CHAT: &[u8] = b"pigeon/lab/delivery/1";
const CHANNEL: Id = [4; 16]; // fixture's only public channel
const GUEST: Id = [5; 16];
const MAX_ROSTER: usize = 8192;
const CLAIM: usize = 16 + 32 + 64;
const DEADLINE: Duration = Duration::from_secs(60);

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}
fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).unwrap();
    bytes
}
fn signing_key() -> SigningKey {
    let mut bytes = Zeroizing::new([0; 32]);
    getrandom::fill(&mut *bytes).unwrap();
    SigningKey::from_bytes(&bytes)
}

async fn local() -> Endpoint {
    let ep = Endpoint::builder(presets::Minimal)
        .clear_address_lookup()
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .alpns(vec![JOIN.to_vec(), CHAT.to_vec()])
        .bind()
        .await
        .unwrap();
    assert_eq!(ep.bound_sockets().len(), 1);
    assert_eq!(ep.bound_sockets()[0].ip(), Ipv4Addr::LOCALHOST);
    ep
}

fn setup(path: &Path, roster: &Roster) -> Store {
    let room = roster.room();
    let mut db = Store::open(path).unwrap();
    db.create_room(room.room_id, "Lab", room.expires_at, now())
        .unwrap();
    db.add_channel(room.room_id, CHANNEL, "general", now())
        .unwrap();
    db.install_roster(roster, now()).unwrap();
    db
}

// Test cancellation must not leave a guest running. Only this fixed test
// executable is started, before any inbound traffic. No peer-provided argv.
struct Guest(Child);
impl Drop for Guest {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
impl Guest {
    fn start(name: &'static str, room: Room, port: u16, invite: &Invite) -> Self {
        let mut child = Self(
            Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", name, "--nocapture"])
                .env_clear()
                .env(CHILD, "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let mut pipe = child.0.stdin.take().unwrap();
        pipe.write_all(&room.owner_key).unwrap(); // independent of invite bytes
        pipe.write_all(&room.owner_id).unwrap();
        pipe.write_all(&room.expires_at.to_be_bytes()).unwrap();
        pipe.write_all(&port.to_be_bytes()).unwrap();
        pipe.write_all(invite.expose().as_bytes()).unwrap();
        child
    }
    async fn finish(mut self) {
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                assert!(status.success(), "guest did not complete");
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

pub async fn exercise(name: &'static str, consent: impl FnOnce(Applicant) -> bool) {
    timeout(DEADLINE, async {
        if std::env::var_os(CHILD).is_some() {
            guest().await;
        } else {
            owner(name, consent).await;
        }
    })
    .await
    .expect("process proof exceeded deadline");
}

async fn accept(ep: &Endpoint, alpn: &[u8]) -> Connection {
    let conn = ep.accept().await.unwrap().await.unwrap();
    assert_eq!(conn.alpn(), alpn);
    conn
}

fn route(ep: &Endpoint, conn: &Connection, room: Room) -> Link {
    Link {
        local: *ep.id().as_bytes(),
        remote: *conn.remote_id().as_bytes(),
        room_id: room.room_id,
        channel_id: CHANNEL,
    }
}

fn view<'a>(room: &'a Room, roster: &'a Roster, local: Id, remote: Id) -> Option<View<'a>> {
    Some(View {
        room,
        local_lease: roster.lease(local)?,
        remote_lease: roster.lease(remote)?,
    })
}

async fn owner(name: &'static str, consent: impl FnOnce(Applicant) -> bool) {
    let ep = local().await;
    let host = signing_key();
    let room = Room {
        room_id: random(),
        owner_id: random(),
        owner_key: host.verifying_key().to_bytes(),
        epoch: 1,
        expires_at: now() + 300,
    };
    let device = *ep.id().as_bytes();
    let initial = Roster::new(room, device, &host, now()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inbox");
    let mut owner_db = setup(&path, &initial);
    let mut guard = OwnerAdmission::open(&mut owner_db, room, device, &host, now()).unwrap();
    let invite = guard.mint(now(), now() + 120).unwrap();
    let child = Guest::start(name, room, ep.bound_sockets()[0].port(), &invite);
    let conn = accept(&ep, JOIN).await;
    let remote = *conn.remote_id().as_bytes();
    let (mut send, bytes) = timeout(Duration::from_secs(5), async {
        let (send, mut recv) = conn.accept_bi().await.unwrap();
        (send, recv.read_to_end(CLAIM).await.unwrap())
    })
    .await
    .unwrap();
    assert_eq!(bytes.len(), CLAIM);
    let member = bytes[..16].try_into().unwrap();
    let signing = bytes[16..48].try_into().unwrap();
    let proof = bytes[48..].try_into().unwrap();
    let review = guard
        .review(&invite, remote, member, signing, proof, now())
        .unwrap();
    assert_eq!(review.applicant().member, GUEST);
    assert!(
        route(&ep, &conn, room)
            .admit(now(), |_| view(&room, &initial, room.owner_id, member))
            .is_err()
    );
    if !consent(review.applicant()) {
        guard.decline(review, now()).unwrap();
        assert!(
            guard
                .review(&invite, remote, member, signing, proof, now())
                .is_err()
        );
        drop(guard);
        assert_eq!(
            owner_db
                .roster(room.room_id, now())
                .unwrap()
                .members()
                .len(),
            1
        );
        // No lease, membership or chat data sent. The guest creates no database.
        send.write_all(&[0]).await.unwrap();
        send.finish().unwrap();
        conn.closed().await;
        ep.close().await;
        child.finish().await;
        eprintln!("Declined before any room state was released.");
        return;
    }
    let roster = guard.approve(review, now()).unwrap();
    assert!(
        guard
            .review(&invite, remote, member, signing, proof, now())
            .is_err()
    );
    drop(guard);
    drop(owner_db);
    let mut reopened = Store::open(&path).unwrap();
    let mut restored = OwnerAdmission::open(&mut reopened, room, device, &host, now()).unwrap();
    assert!(
        restored
            .review(&invite, remote, member, signing, proof, now())
            .is_err()
    );
    drop(restored);
    assert_eq!(
        reopened.roster(room.room_id, now()).unwrap().encode(),
        roster.encode()
    );
    drop(reopened);
    send.write_all(&roster.encode()).await.unwrap();
    send.finish().unwrap();
    conn.closed().await;

    let ingress = Ingress::default();
    for expected in [Some(Receipt::Inserted), Some(Receipt::Duplicate), None] {
        let conn = accept(&ep, CHAT).await;
        let link = route(&ep, &conn, room);
        let attempt = ingress.begin(link.remote).unwrap();
        let mut db = Store::open(&path).unwrap();
        let state = db.roster(room.room_id, now()).unwrap();
        let current = state.room();
        let permit = attempt
            .admit(&link, now(), |_| {
                view(&current, &state, room.owner_id, member)
            })
            .unwrap();
        let (mut send, bytes) = timeout(permit.remaining().unwrap(), async {
            let (send, mut recv) = conn.accept_bi().await.unwrap();
            (send, recv.read_to_end(MAX_FRAME).await.unwrap())
        })
        .await
        .unwrap();
        if expected.is_none() {
            // Admission is not a permanent grant. Revoke a valid, in-flight
            // second frame using a different database handle before commit.
            let fresh = link
                .receive(&bytes, now(), |_| {
                    view(&current, &state, room.owner_id, member)
                })
                .unwrap();
            assert_eq!(fresh.event().author_seq, 2);
            let revoked = state.revoke(member, &host, now()).unwrap();
            Store::open(&path)
                .unwrap()
                .install_roster(&revoked, now())
                .unwrap();
            let result = permit
                .accept_with(&bytes, |scope| {
                    db.receive_and_ack(scope, &bytes, &host, now())
                })
                .unwrap();
            assert!(result.is_err());
            conn.close(1u32.into(), b"");
            continue;
        }
        let (receipt, ack) = permit
            .accept_with(&bytes, |scope| {
                db.receive_and_ack(scope, &bytes, &host, now())
            })
            .unwrap()
            .unwrap();
        assert_eq!(Some(receipt), expected);
        drop(db);
        if expected == Some(Receipt::Inserted) {
            // Simulate the network disappearing after commit, before ACK.
            conn.close(0u32.into(), b"");
        } else {
            send.write_all(&ack).await.unwrap();
            send.finish().unwrap();
            conn.closed().await;
        }
    }
    let db = Store::open(&path).unwrap();
    let state = db.roster(room.room_id, now()).unwrap();
    let updated = state.room();
    assert!(updated.epoch > roster.room().epoch);
    assert!(state.lease(member).is_none());
    let conn = accept(&ep, CHAT).await;
    let link = route(&ep, &conn, room);
    assert_eq!(link.remote, remote);
    assert!(
        ingress
            .begin(link.remote)
            .unwrap()
            .admit(&link, now(), |_| view(
                &updated,
                &state,
                room.owner_id,
                member
            ))
            .is_err()
    );
    conn.close(1u32.into(), b"");
    let rows = db
        .search(room.room_id, CHANNEL, "reconnect", 2, now())
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].author_id, GUEST);
    assert_eq!(db.recent(room.room_id, CHANNEL, 2, now()).unwrap().len(), 1);
    child.finish().await;
    ep.close().await;
    eprintln!(
        "Two processes: committed once, retried after lost ACK, verified signed receipt, rejected revoked guest."
    );
}

fn field<const N: usize>(input: &mut impl Read) -> [u8; N] {
    let mut b = [0; N];
    input.read_exact(&mut b).unwrap();
    b
}

// Read a public trust anchor separately from the short-lived invite. The
// binary pipe simulates an authenticated out-of-band exchange, not a UX.
fn bootstrap() -> (Room, EndpointAddr, Invite) {
    let mut input = std::io::stdin().lock();
    let owner_key = field(&mut input);
    let owner_id = field(&mut input);
    let expires_at = u64::from_be_bytes(field(&mut input));
    let port = u16::from_be_bytes(field(&mut input));
    let mut secret = Zeroizing::new(String::new());
    input.take(512).read_to_string(&mut secret).unwrap();
    let invite = Invite::decode(&secret).unwrap();
    let (room_id, host) = invite.preview(owner_key, now()).unwrap();
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let endpoint = EndpointAddr::from_parts(
        EndpointId::from_bytes(&host).unwrap(),
        [TransportAddr::Ip(addr)],
    );
    (
        Room {
            room_id,
            owner_id,
            owner_key,
            epoch: 1,
            expires_at,
        },
        endpoint,
        invite,
    )
}

async fn guest() {
    let (pin, owner_addr, invite) = bootstrap();
    let ep = local().await;
    let device = *ep.id().as_bytes();
    let key = signing_key();
    let signing = key.verifying_key().to_bytes();
    let conn = ep.connect(owner_addr.clone(), JOIN).await.unwrap();
    assert_eq!(conn.remote_id(), owner_addr.id);
    let (mut send, mut recv) = conn.open_bi().await.unwrap();
    send.write_all(&GUEST).await.unwrap();
    send.write_all(&signing).await.unwrap();
    send.write_all(&invite.proof(GUEST, device, &key))
        .await
        .unwrap();
    drop(invite);
    send.finish().unwrap();
    let response = recv.read_to_end(MAX_ROSTER).await.unwrap();
    conn.close(0u32.into(), b"");
    if response == [0] {
        ep.close().await;
        return;
    }
    let roster = Roster::decode(&response, pin, now()).unwrap();
    let room = roster.room();
    let link = route(&ep, &conn, room);
    link.admit(now(), |_| view(&room, &roster, GUEST, room.owner_id))
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("outbox");
    let mut db = setup(&path, &roster);
    let event = Event {
        room_id: room.room_id,
        channel_id: CHANNEL,
        author_id: GUEST,
        device,
        event_id: random(),
        author_seq: 1,
        lamport: 1,
        created_at: now(),
        epoch: room.epoch,
        reply_to: None,
        body: "Hello after reconnect".into(),
    };
    let signed = room
        .seal(roster.lease(GUEST).unwrap(), &key, event, now())
        .unwrap();
    assert_eq!(
        db.enqueue(&signed, &[room.owner_id], now()).unwrap(),
        Receipt::Inserted
    );
    drop(db);

    let second = random();
    for attempt in 1..=3 {
        let start = std::time::Instant::now();
        let conn = ep.connect(owner_addr.clone(), CHAT).await.unwrap();
        let link = route(&ep, &conn, room);
        let mut db = Store::open(&path).unwrap();
        let queue = db.pending(room.room_id, room.owner_id, 2, now()).unwrap();
        assert_eq!(queue.len(), 1);
        let wire = &queue[0].wire;
        let current = db.roster(room.room_id, now()).unwrap();
        let scope = current.room();
        link.outbound(wire, now(), |_| {
            view(&scope, &current, GUEST, room.owner_id)
        })
        .unwrap();
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        send.write_all(wire).await.unwrap();
        send.finish().unwrap();
        let reply = timeout(Duration::from_secs(5), recv.read_to_end(ACK_LEN))
            .await
            .unwrap();
        if attempt != 2 {
            assert!(reply.is_err() || reply.unwrap().is_empty());
            continue;
        }
        let ack = reply.unwrap();
        assert!(db.apply_ack(&link, wire, &ack, now()).unwrap());
        let took = start.elapsed().as_micros();
        eprintln!("retry_to_verified_ack_us={took}");
        assert!(!db.apply_ack(&link, wire, &ack, now()).unwrap());
        assert!(
            db.pending(room.room_id, room.owner_id, 1, now())
                .unwrap()
                .is_empty()
        );
        conn.close(0u32.into(), b"");
        let in_flight = Event {
            event_id: second,
            author_seq: 2,
            lamport: 2,
            created_at: now(),
            body: "This message should not persist at the owner".into(),
            ..signed.event().clone()
        };
        let next = room
            .seal(roster.lease(GUEST).unwrap(), &key, in_flight, now())
            .unwrap();
        assert_eq!(
            db.enqueue(&next, &[room.owner_id], now()).unwrap(),
            Receipt::Inserted
        );
    }
    let db = Store::open(&path).unwrap();
    let pending = db.pending(room.room_id, room.owner_id, 2, now()).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].event_id, second);
    // The stale guest reconnects; the host must not read an event or return an ACK.
    let conn = ep.connect(owner_addr, CHAT).await.unwrap();
    timeout(Duration::from_secs(5), conn.closed())
        .await
        .unwrap();
    ep.close().await;
}
