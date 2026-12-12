//! Disposable direct and relay QUIC proof. No public relays, credentials, or real data.
#![forbid(unsafe_code)]
use iroh::{Endpoint, EndpointAddr, RelayMode, TransportAddr, endpoint::presets};
use pigeon_core::{Event, Lease, Role, Room, SigningKey};
use pigeon_net::{ALPN, Link, MAX_FRAME, Roster};
use std::{net::Ipv4Addr, time::Duration};

async fn local() -> Endpoint {
    let ep = Endpoint::builder(presets::Minimal)
        .clear_address_lookup()
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .bind_addr((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await
        .unwrap();
    let sockets = ep.bound_sockets();
    assert_eq!(sockets.len(), 1);
    assert!(sockets[0].ip().is_loopback());
    ep
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    tokio::time::timeout(Duration::from_secs(15), proof())
        .await
        .expect("loopback timed out");
}

async fn proof() {
    let a = local().await;
    let b = local().await;
    let addr = EndpointAddr::from_parts(b.id(), [TransportAddr::Ip(b.bound_sockets()[0])]);
    exchange(a, b, addr, false).await;
    relay().await;
}

async fn relay() {
    use iroh_relay::{
        RelayConfig,
        server::{
            CertConfig, RelayConfig as Service, RelayUrls, Server, ServerConfig, TlsConfig,
            testing::self_signed_tls_certs_and_config,
        },
        tls::CaTlsConfig,
    };
    let (certs, server_config) = self_signed_tls_certs_and_config();
    let socket = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let url: iroh::RelayUrl = format!("https://{}", socket.local_addr().unwrap())
        .parse()
        .unwrap();
    let mut service = Service::new((Ipv4Addr::LOCALHOST, 0));
    service.tls =
        Some(TlsConfig::from_https_listener(socket, CertConfig::Manual { server_config }).unwrap());
    service.relay_urls = Some(RelayUrls::new([url.clone()]).unwrap());
    let mut config = ServerConfig::default();
    config.relay = Some(service);
    let server = Server::spawn(config).await.unwrap();
    assert!(server.https_addr().unwrap().ip().is_loopback());
    let build = || {
        Endpoint::builder(presets::Minimal)
            .clear_ip_transports()
            .clear_address_lookup()
            .ca_tls_config(CaTlsConfig::custom_roots(certs.clone()))
            .relay_mode(RelayMode::Custom(
                RelayConfig::new(url.clone(), None).into(),
            ))
            .alpns(vec![ALPN.to_vec()])
            .bind()
    };
    let a = build().await.unwrap();
    let b = build().await.unwrap();
    assert!(a.bound_sockets().is_empty() && b.bound_sockets().is_empty());
    tokio::join!(a.online(), b.online());
    let addr = EndpointAddr::from_parts(b.id(), [TransportAddr::Relay(url)]);
    exchange(a, b, addr, true).await;
    server.shutdown().await.unwrap();
}

async fn exchange(a: Endpoint, b: Endpoint, addr: EndpointAddr, relayed: bool) {
    let (tx, rx) = tokio::join!(a.connect(addr, ALPN), async {
        b.accept().await.unwrap().await.unwrap()
    });
    let tx = tx.unwrap();
    assert_eq!(tx.remote_id(), b.id());
    assert_eq!(rx.remote_id(), a.id());

    // Synthetic signing fixtures are unrelated to ephemeral transport keys.
    let owner = SigningKey::from_bytes(&[1; 32]);
    let guest = SigningKey::from_bytes(&[2; 32]);
    let room = Room {
        room_id: [3; 16],
        owner_id: [4; 16],
        owner_key: owner.verifying_key().to_bytes(),
        epoch: 1,
        expires_at: 200,
    };
    let sender = Link {
        local: *a.id().as_bytes(),
        remote: *tx.remote_id().as_bytes(),
        room_id: room.room_id,
        channel_id: [5; 16],
    };
    let receiver = Link {
        local: *b.id().as_bytes(),
        remote: *rx.remote_id().as_bytes(),
        ..sender
    };
    let host = Lease {
        room_id: room.room_id,
        author_id: room.owner_id,
        device: sender.local,
        signing_key: room.owner_key,
        role: Role::Owner,
        epoch: 1,
        issued_at: 1,
        expires_at: 100,
    };
    let member = Lease {
        author_id: [6; 16],
        device: receiver.local,
        signing_key: guest.verifying_key().to_bytes(),
        role: Role::Member,
        ..host
    };
    let first = room.issue(host, &owner, 1).unwrap();
    let second = room.issue(member, &owner, 1).unwrap();
    let ab = |_: &Link| {
        Some(Roster {
            room: &room,
            local_lease: &first,
            remote_lease: &second,
        })
    };
    let ba = |_: &Link| {
        Some(Roster {
            room: &room,
            local_lease: &second,
            remote_lease: &first,
        })
    };
    sender.admit(2, ab).unwrap();
    receiver.admit(2, ba).unwrap();
    let event = Event {
        room_id: room.room_id,
        channel_id: sender.channel_id,
        author_id: room.owner_id,
        device: sender.local,
        event_id: [7; 16],
        author_seq: 1,
        lamport: 1,
        created_at: 2,
        epoch: 1,
        reply_to: None,
        body: "synthetic".into(),
    };
    let frame = room.seal(&first, &owner, event, 2).unwrap().encode();
    let outgoing = sender.outbound(&frame, 2, ab).unwrap();
    let mut stream = tx.open_uni().await.unwrap();
    stream.write_all(&outgoing.encode()).await.unwrap();
    stream.finish().unwrap();
    let bytes = rx
        .accept_uni()
        .await
        .unwrap()
        .read_to_end(MAX_FRAME)
        .await
        .unwrap();
    assert_eq!(
        receiver.receive(&bytes, 3, ba).unwrap().event().body,
        "synthetic"
    );
    assert!(receiver.receive(&bytes, 3, |_| None).is_err());
    assert!(receiver.receive(&bytes, 100, ba).is_err());
    assert!(
        tx.paths()
            .iter()
            .any(|p| if relayed { p.is_relay() } else { p.is_ip() })
    );
    tx.close(0u32.into(), b"done");
    tokio::join!(a.close(), b.close());
    println!(
        "loopback (relayed={relayed}): authenticated signed message accepted, revoked and expired routes rejected"
    );
}

/// A loopback TCP listener accepts a socket in its kernel backlog but no
/// application completes TLS. Keep the port reserved for the entire test.
#[tokio::test(flavor = "current_thread")]
#[ignore = "loopback only: stalled relay, no fallback"]
async fn stalled_relay_fails_closed() {
    use iroh_relay::{
        RelayConfig, server::testing::self_signed_tls_certs_and_config, tls::CaTlsConfig,
    };
    let socket = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    socket.set_nonblocking(true).unwrap();
    let url: iroh::RelayUrl = format!("https://{}", socket.local_addr().unwrap())
        .parse()
        .unwrap();
    let (certs, _) = self_signed_tls_certs_and_config();
    let build = || {
        Endpoint::builder(presets::Minimal)
            .clear_ip_transports()
            .clear_address_lookup()
            .ca_tls_config(CaTlsConfig::custom_roots(certs.clone()))
            .relay_mode(RelayMode::Custom(
                RelayConfig::new(url.clone(), None).into(),
            ))
            .alpns(vec![ALPN.to_vec()])
            .bind()
    };
    tokio::time::timeout(Duration::from_secs(8), async {
        let a = build().await.unwrap();
        let b = build().await.unwrap();
        assert!(a.bound_sockets().is_empty() && b.bound_sockets().is_empty());
        let addr = EndpointAddr::from_parts(b.id(), [TransportAddr::Relay(url.clone())]);
        let outcome = tokio::time::timeout(Duration::from_secs(2), async {
            tokio::select! {
                result = a.connect(addr, ALPN) => assert!(result.is_err()),
                _ = b.accept() => panic!("unexpected incoming connection"),
                _ = a.online() => panic!("stalled relay reported online"),
            }
        })
        .await;
        // Both the outer dial deadline and a definite transport rejection
        // are acceptable. A false positive with no network attempt is not.
        let _ = outcome;
        let (_stream, source) = socket.accept().expect("relay connection never attempted");
        assert!(source.ip().is_loopback());
        assert!(a.bound_sockets().is_empty() && b.bound_sockets().is_empty());
        tokio::join!(a.close(), b.close());
    })
    .await
    .expect("relay exercise exceeded shutdown budget");
}
