//! Manual field exercise only. No ordinary cargo invocation enables it.
#![forbid(unsafe_code)]
#![cfg(unix)]
mod trial;

use pigeon_admission::{Applicant, Invite};
use pigeon_core::{Key, Room};
use rustix::fs::{Mode, OFlags, open};
use std::{
    fs::File,
    io::{BufRead, IsTerminal, Read, Write},
    net::Ipv4Addr,
    os::unix::fs::MetadataExt,
    path::Path,
    time::Duration,
};

fn key_hex(key: &Key) -> String {
    key.iter().map(|b| format!("{b:02x}")).collect()
}

fn pair(bind: &str, peer: &str) -> Option<(Ipv4Addr, Ipv4Addr)> {
    let local: Ipv4Addr = bind.parse().ok()?;
    let remote: Ipv4Addr = peer.parse().ok()?;
    let acceptable = |ip: Ipv4Addr| ip.is_private() && !matches!(ip.octets()[3], 0 | 255);
    (acceptable(local)
        && acceptable(remote)
        && local != remote
        && local.octets()[..3] == remote.octets()[..3])
        .then_some((local, remote))
}

fn private_file(path: &Path) -> Option<File> {
    if !path.is_absolute() {
        return None;
    }
    let file = File::from(
        open(
            path,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
        )
        .ok()?,
    );
    let meta = file.metadata().ok()?;
    (meta.is_file()
        && meta.nlink() == 1
        && meta.uid() == rustix::process::geteuid().as_raw()
        && meta.mode() & 0o7777 == 0o600
        && meta.len() <= 512)
        .then_some(file)
}

fn offer(room: Room, port: u16, invite: &Invite) -> impl Future<Output = ()> + use<> {
    let mut file = tempfile::Builder::new()
        .prefix("pigeon-lab-")
        .tempfile()
        .unwrap();
    assert!(private_file(file.path()).is_some());
    trial::write_bootstrap(file.as_file_mut(), room, port, invite);
    file.flush().unwrap();
    eprintln!(
        "Owner public pin: {}\nPrivate invitation file: {}\nTransfer securely; expires in at most 120 seconds.",
        key_hex(&room.owner_key),
        file.path().display()
    );
    async move {
        drop(file);
    }
}

fn confirm(applicant: Applicant) -> bool {
    eprintln!(
        "Paste the guest's full public endpoint pin from a trusted second channel within 15s. Blank to decline."
    );
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut line = String::new();
        let ok = std::io::stdin()
            .lock()
            .take(67)
            .read_line(&mut line)
            .is_ok()
            && line.trim_end_matches(['\r', '\n']) == key_hex(&applicant.device);
        let _ = tx.send(ok);
    });
    rx.recv_timeout(Duration::from_secs(15)).unwrap_or(false)
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "two consenting humans on the same isolated private IPv4 /24 only"]
async fn private_pair() {
    let var = |name| std::env::var(name).expect("missing required private trial setting");
    assert!(var("PIGEON_CONSENT") == "isolated-synthetic-trial");
    assert!(
        std::io::stdin().is_terminal() && std::io::stderr().is_terminal(),
        "requires private interactive terminal"
    );
    let (local, remote) = pair(&var("PIGEON_BIND"), &var("PIGEON_PEER"))
        .expect("require two distinct private IPv4 addresses on one /24");
    let approved = tokio::time::timeout(Duration::from_secs(180), async {
        match var("PIGEON_ROLE").as_str() {
            "owner" => trial::owner(trial::endpoint(local).await, remote, offer, confirm).await,
            "guest" => {
                let file = private_file(Path::new(&var("PIGEON_FILE")))
                    .expect("require absolute path to a private mode-0600 file");
                let initial = trial::bootstrap(file, remote);
                assert!(
                    key_hex(&initial.0.owner_key) == var("PIGEON_PIN"),
                    "owner key does not match trusted pin"
                );
                let ep = trial::endpoint(local).await;
                eprintln!("Guest public endpoint pin: {}", key_hex(ep.id().as_bytes()));
                trial::guest(ep, initial).await
            }
            _ => panic!("choose owner or guest"),
        }
    })
    .await
    .expect("trial expired");
    assert!(approved, "declined; no successful two-host result");
}

#[test]
fn restrict_addresses_before_binding() {
    assert!(pair("192.168.5.4", "192.168.5.7").is_some());
    for bad in [
        "0.0.0.0",
        "::1",
        "192.168.5.4",
        "192.168.6.2",
        "10.0.0.1",
        "192.168.5.255",
        "127.0.0.1",
        "example.com",
        "224.0.0.1",
        "192.0.2.2",
    ] {
        assert!(pair("192.168.5.4", bad).is_none());
        assert!(pair(bad, "192.168.5.4").is_none());
    }
    assert!(pair("192.0.2.3", "192.0.2.4").is_none());
}

#[test]
fn reject_unsafe_invite_copies() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invite");
    let file = File::create(&path).unwrap();
    file.set_permissions(std::fs::Permissions::from_mode(0o600))
        .unwrap();
    assert!(private_file(&path).is_some());
    let alias = dir.path().join("alias");
    symlink(&path, &alias).unwrap();
    assert!(private_file(&alias).is_none());
    file.set_permissions(std::fs::Permissions::from_mode(0o644))
        .unwrap();
    assert!(private_file(&path).is_none());
    file.set_permissions(std::fs::Permissions::from_mode(0o600))
        .unwrap();
    file.set_len(513).unwrap();
    assert!(private_file(&path).is_none());
}
