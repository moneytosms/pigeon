use super::*;
use std::{io::Cursor, os::unix::fs::symlink, process::Command};

fn open(home: &Path) -> Server {
    Server {
        home: home.to_owned(),
        db: Mutex::new(Store::owner_store(home).unwrap()),
        stop: false.into(),
        connections: 0.into(),
    }
}

#[test]
fn framing_needs_a_newline_and_an_exact_bound() {
    let payload = json!({"op":"send","text":"one\ntwo"});
    let bytes = frame(&payload, MAX_REQUEST).unwrap();
    let n = bytes.len();
    assert!(frame(&payload, n - 1).is_err());
    assert_eq!(read_frame(&mut Cursor::new(&bytes), n).unwrap(), payload);
    assert!(read_frame(&mut Cursor::new(&bytes), n - 1).is_err());
    assert!(read_frame(&mut Cursor::new(&bytes[..n - 1]), n).is_err());
    assert!(read_frame(&mut Cursor::new(b"broken\n"), n).is_err());
}

#[test]
fn large_reply_works_after_accepting_from_nonblocking_listener() {
    let tmp = tempfile::tempdir().unwrap();
    let listener = UnixListener::bind(tmp.path().join("large.sock")).unwrap();
    listener.set_nonblocking(true).unwrap();
    let path = tmp.path().join("large.sock");
    let server = thread::spawn(move || {
        let (socket, _) = loop {
            match listener.accept() {
                Ok(pair) => break pair,
                Err(e) if e.kind() == ErrorKind::WouldBlock => thread::yield_now(),
                Err(e) => panic!("accept failed: {e}"),
            }
        };
        let mut socket = accepted(socket).unwrap();
        let payload = json!({"data":"x".repeat(64 * 1024)});
        reply(&mut socket, Ok(payload.clone())).unwrap();
        payload
    });
    let mut client = UnixStream::connect(path).unwrap();
    let parsed = read_frame(&mut BufReader::new(&mut client), MAX_RESPONSE).unwrap();
    assert_eq!(parsed["data"]["data"].as_str().unwrap().len(), 64 * 1024);
    assert_eq!(parsed["data"], server.join().unwrap());
}

#[test]
fn single_owner_lock_rejects_links_and_public_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let locked = owner_lock(dir).unwrap().unwrap();
    assert!(owner_lock(dir).unwrap().is_none());
    drop(locked);
    // A parallel subprocess can briefly inherit the CLOEXEC descriptor between
    // fork and exec. Wait for that handoff; a persistent lock still fails.
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if owner_lock(dir).unwrap().is_some() {
            break;
        }
        assert!(Instant::now() < deadline, "owner lock did not release");
        thread::sleep(Duration::from_millis(10));
    }
    let lock = dir.join("daemon.lock");
    let alias = dir.join("link");
    fs::hard_link(&lock, &alias).unwrap();
    assert!(owner_lock(dir).is_err());
    fs::remove_file(&lock).unwrap();
    symlink(&alias, &lock).unwrap();
    assert!(owner_lock(dir).is_err());
    fs::remove_file(&lock).unwrap();
    fs::rename(alias, &lock).unwrap();
    fs::set_permissions(&lock, Permissions::from_mode(0o644)).unwrap();
    assert!(owner_lock(dir).is_err());
}

#[test]
fn scratch_room_persists_but_cannot_impersonate_a_reply() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("state");
    let s = open(&home);
    for key in [
        "author",
        "kind",
        "mine",
        "reply_to",
        "local_name",
        "delivered",
        "target",
        "channel",
    ] {
        let mut forged = json!({"op":"send","text":"ignored"});
        forged[key] = json!("x");
        assert_eq!(s.dispatch(&forged).unwrap_err(), "invalid");
    }
    assert!(s.dispatch(&json!({"op":"exec"})).is_err());
    // A reply names a shared-room message; it never selects a message kind.
    let parent = "a".repeat(32);
    let shared = "b".repeat(32);
    for forged in [
        json!({"op":"send","room":"local","text":"x","reply_to":parent}),
        json!({"op":"send","room":shared,"text":"x","reply_to":"../a"}),
        json!({"op":"send","room":shared,"text":"x","reply_to":parent.to_uppercase()}),
        json!({"op":"send","room":shared,"text":"x","reply_to":{"id":parent}}),
        json!({"op":"tail","room":shared,"reply_to":parent}),
        json!({"op":"send","room":shared,"text":"x","reply_to":parent,"kind":"pigeon"}),
    ] {
        assert_eq!(s.dispatch(&forged).unwrap_err(), "invalid");
    }
    assert_ne!(
        s.dispatch(&json!({"op":"send","room":shared,"text":"x","reply_to":parent}))
            .unwrap_err(),
        "invalid"
    );
    assert!(s.dispatch(&json!({"op":"profile","name":"\n"})).is_err());
    s.store().unwrap().set_owner_name("Mina").unwrap();
    let sent = s.dispatch(&json!({"op":"send","text":"one\ntwo"})).unwrap();
    assert_eq!(sent["kind"], "human");
    assert_eq!(sent["name"], "Mina");
    drop(s);
    let s = open(&home);
    let status = s.dispatch(&json!({"op":"status"})).unwrap();
    assert_eq!(status["name"], "Mina");
    // This build's own versions; no update hint without a newer peer.
    assert_eq!(status["app"], pigeon_room_wire::APP_VERSION);
    assert_eq!(status["protocol"], pigeon_room_wire::PROTOCOL);
    assert!(status.get("update").is_none());
    assert_eq!(
        s.dispatch(&json!({"op":"tail","room":"local","limit":1}))
            .unwrap(),
        json!([sent])
    );
    for limit in [json!(0), json!(101), json!(-1), json!("1")] {
        assert!(s.dispatch(&json!({"op":"tail","limit":limit})).is_err());
    }
    let quiet = s.dispatch(&json!({"op":"notify_settings"})).unwrap();
    assert_eq!(
        quiet,
        json!({"enabled":true,"preview":false,"muted":[],"agents":true,"sound":false})
    );
    let muted = s
        .dispatch(&json!({"op":"notify_settings","room":"abc","muted":true,"preview":true}))
        .unwrap();
    assert_eq!(
        muted,
        json!({"enabled":true,"preview":true,"muted":["abc"],"agents":true,"sound":false})
    );
    let loud = s
        .dispatch(&json!({"op":"notify_settings","sound":true,"agents":false}))
        .unwrap();
    assert_eq!(
        (loud["agents"].clone(), loud["sound"].clone()),
        (json!(false), json!(true))
    );
    for bad in [
        json!({"op":"notify_settings","enabled":"no"}),
        json!({"op":"notify_settings","sound":"/tmp/chime.wav"}),
        json!({"op":"notify_settings","room":"abc"}),
        json!({"op":"notify_settings","muted":true}),
        json!({"op":"notify_settings","room":"a/b","muted":true}),
    ] {
        assert!(s.dispatch(&bad).is_err());
    }
    // Your own notebook never has unread messages.
    assert_eq!(
        s.dispatch(&json!({"op":"read","room":"local"})).unwrap()["unread"],
        0
    );
    // The private notebook has no channels.
    assert_eq!(
        s.dispatch(&json!({"op":"tail","channel":"general"}))
            .unwrap_err(),
        "invalid"
    );
}

#[test]
fn fake_jobs_are_opt_in_and_individually_cancellable() {
    // Isolate environment and process-wide job registry from concurrent tests.
    if std::env::var_os("PIGEON_FIXTURE_SUBPROCESS").is_none() {
        for enabled in ["0", "1"] {
            let result = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "ipc::tests::fake_jobs_are_opt_in_and_individually_cancellable",
                ])
                .env("PIGEON_FIXTURE_SUBPROCESS", "1")
                .env("PIGEON_TEST_PROVIDER", enabled)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{} {}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            );
            assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
        }
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let s = open(&tmp.path().join("state"));
    let ask = json!({"op":"ask","provider":"fake","question":"test"});
    if std::env::var("PIGEON_TEST_PROVIDER").unwrap() == "0" {
        assert_eq!(s.dispatch(&ask).unwrap_err(), "provider_unavailable");
        return;
    }
    assert_eq!(s.dispatch(&ask).unwrap()["answer"], "[fake] test");
    let list = s
        .dispatch(&json!({"op":"sessions","provider":"fake"}))
        .unwrap();
    let query =
        json!({"op":"query","provider":"fake","session_id":list[0]["id"],"question":"read"});
    assert_eq!(s.dispatch(&query).unwrap()["answer"], "[fake] read");
    let cancel = json!({"op":"cancel","request_id":"slow"});
    thread::scope(|scope| {
        let slow = scope.spawn(|| {
            s.dispatch(&json!({"op":"ask","provider":"fake","request_id":"slow","question":"wait"}))
        });
        let until = Instant::now() + Duration::from_secs(1);
        while s.dispatch(&cancel).is_err() {
            assert!(Instant::now() < until);
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(slow.join().unwrap().unwrap_err(), "cancelled");
    });
    assert_eq!(s.dispatch(&cancel).unwrap_err(), "not_found");
    assert_eq!(s.dispatch(&ask).unwrap()["answer"], "[fake] test");
    s.dispatch(&json!({"op":"stop"})).unwrap();
    assert_eq!(s.dispatch(&ask).unwrap_err(), "stopping");
}

#[test]
fn search_reads_local_notes_newest_first_and_validates_input() {
    let tmp = tempfile::tempdir().unwrap();
    let s = open(&tmp.path().join("state"));
    s.store().unwrap().set_owner_name("Mina").unwrap();
    for text in ["Plan for Friday", "groceries", "friday retro notes"] {
        s.dispatch(&json!({"op":"send","text":text})).unwrap();
    }
    let texts = |q: Value| -> Vec<String> {
        s.dispatch(&q)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                assert_eq!(m["room"], "local");
                assert_eq!(m["room_name"], "Local");
                m["text"].as_str().unwrap().to_owned()
            })
            .collect()
    };
    // Without a display name there are no shared rooms, so only notes match.
    assert_eq!(
        texts(json!({"op":"search","query":"FRIDAY"})),
        ["friday retro notes", "Plan for Friday"]
    );
    assert_eq!(
        texts(json!({"op":"search","query":"friday","room":"local","limit":1})),
        ["friday retro notes"]
    );
    assert_eq!(
        texts(json!({"op":"search","query":"mina groceries"})),
        ["groceries"]
    );
    for bad in [
        json!({"op":"search"}),
        json!({"op":"search","query":""}),
        json!({"op":"search","query":7}),
        json!({"op":"search","query":"a\u{7}"}),
        json!({"op":"search","query":"x".repeat(201)}),
        json!({"op":"search","query":"a b c d e f g h i"}),
        json!({"op":"search","query":"a","limit":0}),
        json!({"op":"search","query":"a","limit":51}),
        json!({"op":"search","query":"a","room":""}),
        json!({"op":"search","query":"a","room":5}),
    ] {
        assert!(s.dispatch(&bad).is_err(), "{bad}");
    }
}
