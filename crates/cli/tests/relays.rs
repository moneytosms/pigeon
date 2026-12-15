#![cfg(unix)]
//! Relay settings go through the real daemon and survive a restart. No room
//! exists, so the daemon never starts networking and nothing is dialled.
use serde_json::Value;
use std::{os::unix::fs::PermissionsExt, path::Path, process::Command};

fn pigeon(home: &Path, args: &[&str]) -> (bool, Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_pigeon"))
        .env("PIGEON_HOME", home)
        .arg("--json")
        .args(args)
        .output()
        .unwrap();
    let text = if out.status.success() {
        out.stdout
    } else {
        out.stderr
    };
    let value = serde_json::from_slice(&text).unwrap_or(Value::Null);
    (out.status.success(), value)
}

/// Stop the test daemon even when an assertion fails.
struct Stop(std::path::PathBuf);
impl Drop for Stop {
    fn drop(&mut self) {
        let _ = pigeon(&self.0, &["daemon", "stop"]);
    }
}

#[test]
fn relay_settings_persist_across_daemon_restart() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    let home = tmp.path().canonicalize().unwrap().join("state");
    let _stop = Stop(home.clone());
    let run = |args: &[&str]| pigeon(&home, args);
    let (ok, list) = run(&["relay"]);
    assert!(ok, "{list}");
    assert_eq!(list["data"]["custom"], false);
    assert_eq!(list["data"]["relay_only"], true);
    assert_eq!(list["data"]["endpoint"]["running"], false);

    let (ok, err) = run(&["relay", "add", "http://relay.example.org"]);
    assert!(!ok);
    assert_eq!(err["error"], "invalid_relay");
    let (ok, err) = run(&["relay", "add", "https://user@relay.example.org"]);
    assert!(!ok, "{err}");

    let (ok, set) = run(&["relay", "add", "https://Relay.Example.org"]);
    assert!(ok, "{set}");
    assert_eq!(set["data"]["relays"][0], "https://relay.example.org/");
    assert!(run(&["relay", "only", "off"]).0);
    let (ok, status) = run(&["daemon", "status"]);
    assert!(ok);
    assert_eq!(status["data"]["network"]["relay_only"], false);

    assert!(run(&["daemon", "stop"]).0);
    let (ok, list) = run(&["relay", "list"]);
    assert!(ok, "{list}");
    assert_eq!(list["data"]["relays"][0], "https://relay.example.org/");
    assert_eq!(list["data"]["relay_only"], false);
    assert!(run(&["relay", "clear"]).0);
    assert!(run(&["relay", "only", "on"]).0);
}
