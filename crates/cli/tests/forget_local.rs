#![cfg(unix)]
use std::{
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};
fn run(cmd: &str, path: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_pigeon"))
        .arg(cmd)
        .arg(path)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}
fn create(path: &Path, body: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pigeon"))
        .arg("local")
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        child.stdin.take().unwrap(),
        "{body}\n/switch backend\n{body}\n/quit"
    )
    .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .strip_prefix("Room ")
        .unwrap()
        .to_owned()
}
#[test]
fn forget_requires_exact_confirmation_and_never_creates_a_missing_directory() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("private");
    let id = "00000000000000000000000000000001";
    assert!(
        !run("forget-local", &dir, &[id, "--confirm", id])
            .status
            .success()
    );
    assert!(!dir.exists());
    let room = create(&dir, "only in target");
    let other = create(&dir, "separate session");
    let forget = |args: &[&str]| run("forget-local", &dir, args);
    let malformed = "+1000000000000000000000000000000";
    for args in [
        vec![&room[..]],
        vec![&room, "--yes", &room],
        vec![&room, "--confirm", &other],
        vec![&room, "--confirm", &room, "extra"],
        vec![malformed, "--confirm", malformed],
    ] {
        let r = forget(&args);
        assert!(!r.status.success());
        assert!(r.stdout.is_empty());
    }
    let history = |room: &str, ch: &str| run("history", &dir, &[room, ch]).stdout;
    assert_eq!(history(&room, "general"), b"[1] only in target\n");
    let args = [room.as_str(), "--confirm", room.as_str()];
    let removed = forget(&args);
    assert!(removed.status.success());
    assert!(removed.stderr.is_empty());
    assert!(
        !String::from_utf8(removed.stdout)
            .unwrap()
            .contains("only in target")
    );
    for ch in ["general", "backend"] {
        assert_eq!(history(&room, ch), b"No local messages.\n");
        let snapshot = run("snapshot", &dir, &[&room, ch]);
        assert!(!snapshot.status.success());
        assert!(snapshot.stdout.is_empty());
    }
    assert_eq!(history(&other, "general"), b"[1] separate session\n");
    assert!(!forget(&args).status.success());
}
