//! Black-box CLI checks. Separate processes and private directories, not separate hosts.
#![cfg(unix)]

use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

const CLI: &str = env!("CARGO_BIN_EXE_pigeon");

fn history(dir: &Path, room: &str, channel: &str) -> String {
    let out = Command::new(CLI)
        .arg("history")
        .arg(dir)
        .args([room, channel])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(out.stderr.is_empty());
    String::from_utf8(out.stdout).unwrap()
}

// Wait for the application's save confirmation, not a sleep or a WAL side effect.
// Keep stdin open until kill so that no EOF-triggered shutdown can mask a failure.
fn interrupt_after_commit(dir: &Path, marker: &str) -> String {
    let mut child = Command::new(CLI)
        .arg("local")
        .arg(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (send, recv) = mpsc::sync_channel(1);
    let reader = std::thread::spawn(move || {
        let mut lines = BufReader::new(stdout).lines();
        let line = lines.next().unwrap().unwrap();
        let room = line.strip_prefix("Room ").unwrap();
        assert_eq!(room.len(), 32);
        assert!(room.bytes().all(|b| b.is_ascii_hexdigit()));
        for line in lines.take(24) {
            if line.unwrap() == "Saved #backend" {
                send.send(room.to_owned()).unwrap();
                return;
            }
        }
    });
    let mut stdin = child.stdin.take().unwrap();
    let write = writeln!(stdin, "{marker}\n/switch backend\nbackend {marker}");
    let received = recv.recv_timeout(Duration::from_secs(15));
    let killed = child.kill();
    let status = child.wait().unwrap();
    drop(stdin);
    reader.join().unwrap();
    assert!(write.is_ok() && killed.is_ok() && !status.success());
    received.expect("no backend save confirmation before the deadline")
}

#[test]
fn committed_history_survives_abrupt_exit_and_stays_in_its_scope() {
    let tmp = tempfile::tempdir().unwrap();
    let first = tmp.path().join("first");
    let second = tmp.path().join("second");
    let a = interrupt_after_commit(&first, "alpha");
    let b = interrupt_after_commit(&second, "bravo");
    assert_ne!(a, b);
    // Reopen a crashed profile as a fresh identity. Old text must never be
    // returned from its full-text index in a newly created room.
    let mut child = Command::new(CLI)
        .arg("local")
        .arg(&first)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        child.stdin.take().unwrap(),
        "/search alpha\ncharlie\n/search charlie\n/quit"
    )
    .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success() && out.stderr.is_empty());
    let text = String::from_utf8(out.stdout).unwrap();
    let c = text.lines().next().unwrap().strip_prefix("Room ").unwrap();
    assert_ne!(a, c);
    assert!(!text.contains("alpha"));
    assert!(text.contains("No local messages."));
    assert!(text.contains("[1] charlie"));
    assert_eq!(history(&first, &a, "general"), "[1] alpha\n");
    assert_eq!(history(&first, &a, "backend"), "[2] backend alpha\n");
    assert_eq!(history(&first, c, "general"), "[1] charlie\n");
    assert_eq!(history(&second, &b, "general"), "[1] bravo\n");
    assert_eq!(history(&second, &a, "general"), "No local messages.\n");
    assert_eq!(history(&first, &b, "general"), "No local messages.\n");
}
