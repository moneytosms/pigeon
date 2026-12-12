use super::*;
use std::sync::atomic::Ordering;
use tokio::time::Instant;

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
    assert!(pair::decode_code(&code, &pin).is_ok());
    for bad in [
        "",
        "/tmp/invite",
        "🚫",
        &"a".repeat(1025),
        &code[2..],
        &code.to_uppercase(),
    ] {
        assert!(pair::decode_code(bad, &pin).is_err());
    }
    for offset in [0, 8, 16, 48, 64, 72, 74, 374, 437] {
        let mut changed = Zeroizing::new(code.as_bytes().to_vec());
        changed[2 * offset] = if changed[2 * offset] == b'0' {
            b'1'
        } else {
            b'0'
        };
        assert!(pair::decode_code(std::str::from_utf8(&changed).unwrap(), &pin).is_err());
    }
    let guest = Guest::new().await.unwrap();
    let expected = guest.pin();
    assert!(pair::decode_code(&code, &expected).is_err());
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
