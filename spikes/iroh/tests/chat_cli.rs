//! Exercise the actual terminal entry points, not a bypass of approval.
//! Only disposable fixtures and loopback sockets. Run with --ignored.
#![cfg(unix)]
#![forbid(unsafe_code)]
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(15);

struct Terminal {
    child: Child,
    lines: Receiver<String>,
}

impl Terminal {
    fn new(role: &str, tmp: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_chat"))
            .arg(role)
            .env("TMPDIR", tmp)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let output = child.stdout.take().unwrap();
        let (send, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    return;
                }
            }
        });
        Self { child, lines }
    }
    fn expect(&self, prefix: &str) -> String {
        let start = Instant::now();
        loop {
            let line = self
                .lines
                .recv_timeout(WAIT.saturating_sub(start.elapsed()))
                .expect("missing CLI output");
            if let Some(value) = line.strip_prefix(prefix) {
                return value.to_owned();
            }
            assert!(!line.starts_with("Room open"), "unexpected admission");
        }
    }
    fn send(&mut self, text: &str) {
        writeln!(self.child.stdin.as_mut().unwrap(), "{text}").unwrap();
    }
    fn exit(&mut self, success: bool) {
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert_eq!(status.code(), Some(if success { 0 } else { 1 }));
                break;
            }
            assert!(start.elapsed() < WAIT, "CLI did not shut down");
            std::thread::sleep(Duration::from_millis(25));
        }
        for line in self.lines.iter() {
            assert!(!line.starts_with("Room open"), "unexpected admission");
            assert!(
                !line.contains("unapproved text"),
                "pre-admission content leaked"
            );
        }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn request(tmp: &Path) -> (Terminal, Terminal, String) {
    let host = Terminal::new("host", tmp);
    let file = host.expect("Private invite file: ");
    let owner = host.expect("Host public pin: ");
    let mut guest = Terminal::new("join", tmp);
    let pin = guest.expect("Guest public pin: ");
    guest.send(&file);
    guest.send(&owner);
    host.expect("Guest waiting.");
    (host, guest, pin)
}

#[test]
#[ignore = "two local terminals, encrypted loopback only"]
fn approved_duplex_and_clean_exit() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut host, mut guest, pin) = request(tmp.path());
    host.send(&format!("/approve {pin}"));
    host.expect("Room open");
    guest.expect("Room open");
    host.send("Hello from host");
    assert_eq!(guest.expect("Host: "), "Hello from host");
    host.expect("Delivered.");
    guest.send("Hello from guest");
    assert_eq!(host.expect("Guest: "), "Hello from guest");
    guest.expect("Delivered.");
    guest.send("//leave");
    assert_eq!(host.expect("Guest: "), "/leave");
    guest.expect("Delivered.");
    host.send("/pending");
    assert_eq!(host.expect("Awaiting receipt: "), "0");
    host.send("/quit");
    guest.send("/leave");
    guest.exit(true);
    host.exit(true);
    assert_eq!(tmp.path().read_dir().unwrap().count(), 0);
}

#[test]
#[ignore = "two local terminals, encrypted loopback only"]
fn refusal_stops_both_sides() {
    let tmp = tempfile::tempdir().unwrap();
    for refusal in [
        "/decline",
        "/approve 0000000000000000000000000000000000000000000000000000000000000000",
    ] {
        let (mut host, mut guest, _) = request(tmp.path());
        guest.send("unapproved text");
        host.send(refusal);
        host.exit(false);
        guest.exit(false);
        assert_eq!(tmp.path().read_dir().unwrap().count(), 0);
    }
}

#[test]
#[ignore = "disposable malformed invitation, no remote traffic"]
fn invalid_invite_or_pin_denies_admission() {
    let tmp = tempfile::tempdir().unwrap();
    let mut invalid = tempfile::NamedTempFile::new_in(tmp.path()).unwrap();
    invalid.write_all(b"not an invitation").unwrap();
    invalid.flush().unwrap();
    for owner in ["bad pin", &"00".repeat(32)] {
        let mut guest = Terminal::new("join", tmp.path());
        guest.expect("Guest public pin: ");
        guest.send(invalid.path().to_str().unwrap());
        guest.send(owner);
        guest.exit(false);
    }
    // Invalid input is never consumed or unlinked as if it belonged to us.
    assert_eq!(std::fs::read(invalid.path()).unwrap(), b"not an invitation");
}

#[test]
#[ignore = "entry-point rejection with inert loopback-only inputs"]
fn relay_selection_refuses_invalid_origins_before_prompts() {
    // Passing --tui on a pipe would normally fail at the interactive check.
    // Invalid relay configuration must be rejected even earlier.
    let tmp = tempfile::tempdir().unwrap();
    for role in ["host", "join"] {
        for origin in ["http://127.0.0.1:1", "https://127.0.0.1:1/not-an-origin"] {
            for interactive in [false, true] {
                let mut cmd = Command::new(env!("CARGO_BIN_EXE_chat"));
                cmd.args([role, "--relay", origin])
                    .env("TMPDIR", tmp.path())
                    .stdin(Stdio::null());
                if interactive {
                    cmd.arg("--tui");
                }
                let out = cmd.output().unwrap();
                assert_eq!(out.status.code(), Some(1));
                assert!(out.stdout.is_empty(), "unexpected admission prompt");
                assert!(String::from_utf8_lossy(&out.stderr).contains("HTTPS relay origin"));
                assert!(tmp.path().read_dir().unwrap().next().is_none());
            }
        }
    }
}
