use super::*;
use std::sync::atomic::Ordering;
use tokio::time::Instant;

#[cfg(windows)]
async fn pair() -> (Chat, Chat) {
    let mut owner = Session::host_code().await.unwrap();
    let guest = Guest::new().await.unwrap();
    let code = owner.invite_code().unwrap();
    let pin = owner.pin();
    let expected = guest.pin();
    let (a, b) = tokio::join!(
        async {
            owner
                .review()
                .await
                .unwrap()
                .approve(&expected)
                .await
                .unwrap()
        },
        guest.join_code(&code, &pin)
    );
    (a, b.unwrap())
}

#[cfg(unix)]
async fn pair() -> (Chat, Chat) {
    let owner = Session::host().await.unwrap();
    let guest = Guest::new().await.unwrap();
    let path = owner.invite_path().to_owned();
    let pin = owner.pin();
    let expected = guest.pin();
    let (left, right) = tokio::join!(
        async {
            let pending = owner.review().await.unwrap();
            assert_eq!(pending.pin(), expected);
            pending.approve(&expected).await.unwrap()
        },
        guest.join(&path, &pin)
    );
    assert!(!path.exists());
    (left, right.unwrap())
}
async fn read(chat: &mut Chat) -> String {
    timeout(Duration::from_secs(3), chat.receive())
        .await
        .unwrap()
        .unwrap()
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "two disposable local endpoints"]
async fn local_burst() {
    let (mut owner, mut guest) = pair().await;
    let start = Instant::now();
    for n in 0..20 {
        let a = format!("owner {n} 🪶");
        let b = format!("guest {n}");
        let (left, right) = tokio::join!(owner.send(&a), guest.send(&b));
        assert_eq!(left, Ok(Delivery::Delivered));
        assert_eq!(right, Ok(Delivery::Delivered));
        assert_eq!(read(&mut guest).await, a);
        assert_eq!(read(&mut owner).await, b);
    }
    eprintln!(
        "40 simultaneous-direction deliveries in {:?} (local test profile)",
        start.elapsed()
    );
    assert_eq!(owner.pending(), Ok(0));
    assert_eq!(guest.pending(), Ok(0));
    tokio::join!(owner.close(), guest.close());
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "one deliberately lost ACK"]
async fn interrupted_receipt() {
    let (mut a, mut b) = pair().await;
    b.drop_ack.store(true, Ordering::SeqCst);
    assert_eq!(a.send("once").await, Ok(Delivery::Delivered));
    assert!(!b.drop_ack.load(Ordering::SeqCst));
    assert_eq!(a.pending(), Ok(0));
    assert_eq!(read(&mut b).await, "once");
    assert!(
        timeout(Duration::from_millis(60), b.receive())
            .await
            .is_err()
    );
    let message = "  plan: 👩🏽‍💻\n\nകേരളം: e\u{301} 🧑‍🚀\n ";
    assert_eq!(a.send(message).await, Ok(Delivery::Delivered));
    assert_eq!(read(&mut b).await.as_bytes(), message.as_bytes());
    let max = "x".repeat(4096);
    assert_eq!(a.send(&max).await, Ok(Delivery::Delivered));
    assert_eq!(read(&mut b).await, max);
    for invalid in [
        " \t",
        "first\r\nsecond",
        "embedded\ttab",
        &"x\n".repeat(MAX_MESSAGE_LINES),
        "x\u{1b}[2J",
        "x\u{202e}",
        &"x".repeat(4097),
    ] {
        assert_eq!(a.send(invalid).await, Err(Error::Invalid));
    }
    assert_eq!(b.revoke(), Err(Error::Denied));
    a.revoke().unwrap();
    assert_eq!(a.send("after revoke").await, Err(Error::Closed));
    tokio::join!(a.close(), b.close());
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "disconnect before a send and cancel a reconnect"]
async fn offline_queue() {
    let (mut a, b) = pair().await;
    b.close().await;
    assert!(
        timeout(Duration::from_millis(150), a.send("pending"))
            .await
            .is_err()
    );
    assert_eq!(a.pending(), Ok(1));
    for i in 1..8 {
        assert_eq!(a.send(&format!("queued {i}")).await, Ok(Delivery::Queued));
    }
    assert_eq!(a.send("over capacity").await, Err(Error::Full));
    assert_eq!(
        timeout(Duration::from_secs(10), a.retry()).await.unwrap(),
        Ok(0)
    );
    assert_eq!(a.pending(), Ok(8));
    a.revoke().unwrap();
    assert_eq!(a.retry().await, Err(Error::Closed));
    a.close().await;
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
#[ignore = "explicit refusal and independent pin verification"]
async fn decline_and_pin() {
    for wrong_pin in [false, true] {
        let s = Session::host().await.unwrap();
        let path = s.invite_path().to_owned();
        let pin = s.pin();
        assert!(matches!(
            Guest::new().await.unwrap().join(&path, "wrong").await,
            Err(Error::Denied)
        ));
        let g = Guest::new().await.unwrap();
        let (_, result) = tokio::join!(
            async {
                let pending = s.review().await.unwrap();
                if wrong_pin {
                    assert!(matches!(pending.approve("wrong").await, Err(Error::Denied)));
                } else {
                    pending.decline().await.unwrap();
                }
            },
            g.join(&path, &pin)
        );
        assert!(matches!(result, Err(Error::Denied)));
        assert!(!path.exists());
    }
}

#[cfg(unix)]
#[tokio::test(flavor = "current_thread")]
#[ignore = "pre-approval cancellation, slow claimant, and lease deadline"]
async fn interrupted_join() {
    let host = Session::host().await.unwrap();
    let file = host.invite_path().to_owned();
    let pin = host.pin();
    let (_, peer, _) = pair::read(&file, &pin).unwrap();
    // A peer aborting its claim or stalling before writing cannot consume
    // the invitation. Only send ordinary QUIC lifecycle signals.
    let partial = Device::new().await.unwrap();
    let conn = bounded(IO, peer.dial(&partial.ep, JOIN)).await.unwrap();
    conn.close(0u32.into(), b"");
    let waiting = bounded(IO, peer.dial(&partial.ep, JOIN)).await.unwrap();
    timeout(IO + IO, waiting.closed()).await.unwrap();
    partial.ep.close().await;
    assert!(file.exists());
    let guest = Guest::new().await.unwrap();
    let expected = guest.pin();
    let (left, right) = tokio::join!(
        async {
            let pending = host.review().await.unwrap();
            pending.approve(&expected).await.unwrap()
        },
        guest.join(&file, &pin)
    );
    let mut right = right.unwrap();
    right.expire_for_test();
    assert_eq!(right.receive().await, Err(Error::Expired));
    assert_eq!(right.send("late").await, Err(Error::Expired));
    assert_eq!(right.retry().await, Err(Error::Expired));
    tokio::join!(left.close(), right.close());
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "one-shot memory handoff, two disposable local endpoints"]
async fn code_pair() {
    let mut owner = Session::host_code().await.unwrap();
    let pin = owner.pin();
    let code = owner.invite_code().unwrap();
    assert!(owner.invite_code().is_err());
    assert_eq!(code.len(), 876);
    assert!(pair::decode_code(&code, &pin, None).is_ok());
    for bad in [
        "",
        "/tmp/invite",
        "🚫",
        &"a".repeat(1025),
        &code[2..],
        &code.to_uppercase(),
    ] {
        assert!(pair::decode_code(bad, &pin, None).is_err());
    }
    for offset in [0, 8, 16, 48, 64, 72, 74, 374, 437] {
        let mut changed = Zeroizing::new(code.as_bytes().to_vec());
        changed[2 * offset] = if changed[2 * offset] == b'0' {
            b'1'
        } else {
            b'0'
        };
        assert!(pair::decode_code(std::str::from_utf8(&changed).unwrap(), &pin, None).is_err());
    }
    let guest = Guest::new().await.unwrap();
    let expected = guest.pin();
    assert!(pair::decode_code(&code, &expected, None).is_err());
    let (mut a, b) = tokio::join!(
        async {
            let review = owner.review().await.unwrap();
            assert_eq!(review.pin(), expected);
            review.approve(&expected).await.unwrap()
        },
        guest.join_code(&code, &pin)
    );
    drop(code);
    let mut b = b.unwrap();
    assert!(a.volatile() && b.volatile());
    assert_eq!(a.send("one").await, Ok(Delivery::Delivered));
    assert_eq!(read(&mut b).await, "one");
    assert_eq!(b.send("two").await, Ok(Delivery::Delivered));
    assert_eq!(read(&mut a).await, "two");
    tokio::join!(a.close(), b.close());
}

#[test]
fn paired_text_limits() {
    assert!(valid_message(":"));
    assert!(valid_message("☕️: 👩🏽‍💻\ne\u{301}\n"));
    assert!(valid_message(&"🪶".repeat(1024)));
    assert!(!valid_message(&("🪶".repeat(1024) + "x")));
    assert!(valid_message(&("a".to_owned() + &"\n".repeat(15))));
    assert!(!valid_message(&("a".to_owned() + &"\n".repeat(16))));
    assert!(valid_message(&("a".repeat(4081) + &"\n".repeat(15))));
    for text in [
        "",
        " ",
        "\n",
        " \n\u{2003}",
        "a\r\nb",
        "a\u{2028}b",
        "a\u{2029}b",
    ] {
        assert!(!valid_message(text));
    }
    for n in (0..=31)
        .chain(127..=159)
        .chain([0x061c, 0x200e, 0x200f])
        .chain(0x202a..=0x202e)
        .chain(0x2066..=0x2069)
    {
        let c = char::from_u32(n).unwrap();
        assert_eq!(valid_message(&format!("a{c}b")), c == '\n', "U+{n:04X}");
    }
}

#[test]
fn relay_origin_boundaries() {
    for valid in ["https://relay.example", "https://relay.example:8443"] {
        assert!(RelayRoute::parse(valid).is_ok());
    }
    for bad in [
        "",
        "http://relay.example",
        "https://localhost",
        "https://127.0.0.1:443",
        "https://[::1]",
        "https://relay.example/",
        "https://relay.example/path",
        "https://relay.example:0",
        "https://relay.example:443",
        "https://relay.example.",
        "https://relay.example#fragment",
        "https://relay.example?target=x",
        "https://user@relay.example",
        "https://Relay.example",
        "https://relay.localhost",
        "https://relay..example",
        "https://-relay.example",
        " https://relay.example",
    ] {
        assert!(RelayRoute::parse(bad).is_err());
    }
}

// Only this test build can construct a route with synthetic certificate roots.
// Both peers still negotiate a real HTTPS Iroh relay, QUIC, signed admission,
// message verification and receipts. No outside origin or address lookup.
#[tokio::test(flavor = "current_thread")]
#[ignore = "isolated HTTPS relay, two actual paired-mode endpoints"]
async fn relay_pair() {
    use iroh_relay::{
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
    let route = RelayRoute {
        url,
        roots: CaTlsConfig::custom_roots(certs),
    };
    let mut owner = Session::host_relay(route.clone()).await.unwrap();
    let pin = owner.pin();
    let code = owner.invite_code().unwrap();
    assert!(owner.invite_code().is_err());
    assert!(pair::decode_code(&code, &pin, None).is_err());
    let other = RelayRoute::parse("https://other.example").unwrap();
    assert!(pair::decode_code(&code, &pin, Some(&other)).is_err());
    let guest = Guest::new_relay(route.clone()).await.unwrap();
    let expected = guest.pin();
    let (mut a, b) = tokio::join!(
        async {
            let pending = owner.review().await.unwrap();
            assert_eq!(pending.pin(), expected);
            pending.approve(&expected).await.unwrap()
        },
        guest.join_code(&code, &pin)
    );
    let mut b = b.unwrap();
    for peer in [&a, &b] {
        assert!(peer.relay_only() && peer.no_ip_route() && peer.volatile());
    }
    b.drop_ack.store(true, Ordering::SeqCst);
    assert_eq!(a.send("One copy 🕊").await, Ok(Delivery::Delivered));
    assert_eq!(read(&mut b).await, "One copy 🕊");
    assert!(
        timeout(Duration::from_millis(80), b.receive())
            .await
            .is_err()
    );
    assert_eq!(b.send("Reply\nരണ്ട്").await, Ok(Delivery::Delivered));
    assert_eq!(read(&mut a).await, "Reply\nരണ്ട്");
    let initial = a.expires_at();
    for elapsed in [930, 1860] {
        OFFSET.set(elapsed);
        assert_eq!(b.send("renewed via relay").await, Ok(Delivery::Delivered));
        assert_eq!(read(&mut a).await, "renewed via relay");
        assert_eq!(a.expires_at(), b.expires_at());
        assert!(a.expires_at() > initial);
    }
    assert!(now().unwrap() > initial);
    a.revoke().unwrap();
    assert_eq!(a.send("after revoke").await, Err(Error::Closed));
    tokio::join!(a.close(), b.close());
    OFFSET.set(0);
    #[cfg(unix)]
    {
        // Native code and terminal handoffs use exactly the same signed bytes.
        // No paste into argv or terminal scrollback during a real handoff.
        let mut owner = Session::host_relay(route.clone()).await.unwrap();
        let code = owner.invite_code().unwrap();
        let pin = owner.pin();
        let mut transfer = tempfile::NamedTempFile::new().unwrap();
        use std::io::Write;
        writeln!(transfer, "{}", code.as_str()).unwrap();
        let guest = Guest::new_relay(route.clone()).await.unwrap();
        let expected = guest.pin();
        let (mut a, b) = tokio::join!(
            async {
                owner
                    .review()
                    .await
                    .unwrap()
                    .approve(&expected)
                    .await
                    .unwrap()
            },
            guest.join(transfer.path(), &pin)
        );
        let mut b = b.unwrap();
        assert!(a.volatile() && !b.volatile());
        assert_eq!(b.send("from terminal").await, Ok(Delivery::Delivered));
        assert_eq!(read(&mut a).await, "from terminal");
        tokio::join!(a.close(), b.close());
        let owner = Session::host_relay_file(route.clone()).await.unwrap();
        let pin = owner.pin();
        let code = Zeroizing::new(std::fs::read_to_string(owner.invite_path()).unwrap());
        let guest = Guest::new_relay(route.clone()).await.unwrap();
        let expected = guest.pin();
        let (mut a, b) = tokio::join!(
            async {
                owner
                    .review()
                    .await
                    .unwrap()
                    .approve(&expected)
                    .await
                    .unwrap()
            },
            guest.join_code(&code, &pin)
        );
        let mut b = b.unwrap();
        assert!(!a.volatile() && b.volatile());
        assert_eq!(a.send("to desktop").await, Ok(Delivery::Delivered));
        assert_eq!(read(&mut b).await, "to desktop");
        tokio::join!(a.close(), b.close());
        // The terminal uses a private invite file with the same signed code.
        let owner = Session::host_relay_file(route.clone()).await.unwrap();
        let path = owner.invite_path().to_owned();
        let pin = owner.pin();
        let guest = Guest::new_relay(route).await.unwrap();
        let (left, right) = tokio::join!(
            async { owner.review().await.unwrap().decline().await },
            guest.join(&path, &pin)
        );
        assert!(left.is_ok() && matches!(right, Err(Error::Denied)));
        assert!(!path.exists());
    }
    server.shutdown().await.unwrap();
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "two disposable local endpoints with accelerated wall clock"]
async fn rolling_pair() {
    let (mut owner, mut guest) = pair().await;
    let first = owner.expires_at();
    for i in 1..=4 {
        OFFSET.set(i * 930);
        let previous = guest.expires_at();
        if i == 1 {
            // Idle terminal or desktop: a pending receive renews without a keystroke.
            assert!(
                timeout(Duration::from_millis(800), guest.receive())
                    .await
                    .is_err()
            );
            assert!(guest.expires_at() > previous);
        }
        if i == 2 {
            owner.drop_ack.store(true, Ordering::SeqCst);
            assert!(guest.send("not committed").await.is_err());
            assert_eq!(guest.pending(), Ok(0));
            assert_eq!(guest.expires_at(), previous);
            assert!(owner.expires_at() > previous);
        }
        assert_eq!(guest.send("next interval").await, Ok(Delivery::Delivered));
        assert_eq!(read(&mut owner).await, "next interval");
        assert_eq!(guest.expires_at(), owner.expires_at());
        assert!(
            guest.expires_at() > previous && guest.expires_at() <= now().unwrap() + SESSION_SECS
        );
        assert_eq!(owner.send("still here").await, Ok(Delivery::Delivered));
        assert_eq!(read(&mut guest).await, "still here");
    }
    assert!(now().unwrap() > first);
    owner.revoke().unwrap();
    assert_eq!(owner.pending(), Err(Error::Closed));
    OFFSET.set(4 * 930 + SESSION_SECS + 2);
    assert_eq!(guest.send("late").await, Err(Error::Expired));
    OFFSET.set(0);
    owner.close().await;
    guest.close().await;
}
