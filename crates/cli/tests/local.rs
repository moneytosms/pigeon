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

#[test]
fn snapshot_is_one_scoped_page_and_declines_regular_file_output() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("private");
    let mut child = Command::new(env!("CARGO_BIN_EXE_pigeon"))
        .arg("local")
        .arg(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        child.stdin.take().unwrap(),
        "first\n/switch backend\nprivate backend\n/quit"
    )
    .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    let out = String::from_utf8(result.stdout).unwrap();
    let room = out.lines().next().unwrap().strip_prefix("Room ").unwrap();
    let mut snapshot = Command::new(env!("CARGO_BIN_EXE_pigeon"));
    snapshot.arg("snapshot").arg(&dir).args([room, "general"]);
    let output = snapshot.output().unwrap();
    assert!(output.status.success());
    let bytes = String::from_utf8(output.stdout).unwrap();
    assert!(bytes.contains(r#""messages":["first"]"#));
    assert!(!bytes.contains("private backend"));
    assert!(!bytes.contains(room));
    let file = tmp.path().join("output");
    snapshot.stdout(std::fs::File::create_new(&file).unwrap());
    let output = snapshot.output().unwrap();
    assert!(!output.status.success());
    assert_eq!(std::fs::metadata(file).unwrap().len(), 0);
}
