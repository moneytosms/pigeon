#![cfg(unix)]
use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn human_only_cli_reopens_history_and_bounds_paste() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("private");
    let mut child = Command::new(env!("CARGO_BIN_EXE_pigeon"))
        .arg("local")
        .arg(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let write = writeln!(
        child.stdin.take().unwrap(),
        "{}hidden\nhello\n/switch backend\n@pigeon \x1b[31m test\n/search test\n/quit",
        "a".repeat(90000)
    );
    let result = child.wait_with_output().unwrap();
    assert!(
        result.status.success() && write.is_ok(),
        "local: {}, stdin: {write:?}, stderr: {}",
        result.status,
        String::from_utf8_lossy(&result.stderr)
    );
    let out = String::from_utf8(result.stdout).unwrap();
    assert!(!out.contains('\x1b'));
    assert!(out.contains("@pigeon"));
    let room = out.lines().next().unwrap().strip_prefix("Room ").unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_pigeon"))
        .arg("history")
        .arg(dir)
        .args([room, "general"])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "history: {}, stderr: {}",
        result.status,
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(result.stdout, b"[1] hello\n");
}
