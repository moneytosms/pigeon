//! Shared by the lean binary and the Tauri shell; keep independent of the server.
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{FileTypeExt, MetadataExt},
        net::UnixStream,
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub(super) fn home_path() -> Result<PathBuf, String> {
    let dir = std::env::var_os("PIGEON_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|s| PathBuf::from(s).join(".pigeon")))
        .filter(|p| p.is_absolute() && p.file_name().is_some())
        .ok_or("invalid_home")?;
    Ok(dir)
}

pub(super) fn verified_home() -> Result<PathBuf, String> {
    let dir = home_path()?;
    let meta = fs::symlink_metadata(&dir).map_err(|_| "unavailable")?;
    if !meta.is_dir()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o077 != 0
    {
        return Err("private_home_required".into());
    }
    Ok(dir)
}

pub(super) fn socket_path() -> Result<PathBuf, String> {
    let path = verified_home()?.join("daemon.sock");
    let meta = fs::symlink_metadata(&path).map_err(|_| "unavailable")?;
    if !meta.file_type().is_socket()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o077 != 0
    {
        return Err("invalid_socket".into());
    }
    Ok(path)
}

pub(super) fn read_frame(input: &mut impl BufRead, cap: usize) -> Result<Value, String> {
    let mut bytes = Vec::new();
    input
        .take(cap as u64 + 1)
        .read_until(b'\n', &mut bytes)
        .map_err(|_| "unavailable")?;
    if bytes.is_empty() {
        return Err("disconnected".into());
    }
    if bytes.len() > cap || bytes.last() != Some(&b'\n') {
        return Err("invalid_frame".into());
    }
    serde_json::from_slice(&bytes).map_err(|_| "invalid_json".into())
}
pub(super) const MAX_REQUEST: usize = 256 * 1024;
pub(super) const MAX_RESPONSE: usize = 8 * 1024 * 1024;
pub(super) fn frame(data: &Value, cap: usize) -> Result<Vec<u8>, String> {
    let mut bytes = serde_json::to_vec(data).map_err(|_| "invalid_json")?;
    bytes.push(b'\n');
    if bytes.len() > cap {
        return Err("too_large".into());
    }
    Ok(bytes)
}

fn open(req: &Value) -> Result<BufReader<UnixStream>, String> {
    let data = frame(req, MAX_REQUEST)?;
    let mut stream = UnixStream::connect(socket_path()?).map_err(|_| "unavailable")?;
    let timeout = match req["op"].as_str() {
        Some("status") => 3,
        // A hook must never hold up the agent that runs it.
        Some("watch_event" | "watch_poll") => 2,
        Some("ask" | "query") => 180,
        _ => 45,
    };
    stream
        .set_read_timeout(Some(Duration::from_secs(timeout)))
        .map_err(|_| "unavailable")?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|_| "unavailable")?;
    stream.write_all(&data).map_err(|_| "unavailable")?;
    Ok(BufReader::new(stream))
}

fn receive(input: &mut impl BufRead) -> Result<Value, String> {
    let mut value = read_frame(input, MAX_RESPONSE)?;
    if value["ok"] == true {
        Ok(value["data"].take())
    } else {
        Err(value["error"]
            .as_str()
            .unwrap_or("invalid_response")
            .to_owned())
    }
}

pub fn request(req: &Value) -> Result<Value, String> {
    if req["op"] != "stop" {
        return receive(&mut open(req)?);
    }
    // The stop acknowledgement arrives before other clients have drained.
    // Wait for this socket to be retired so an immediate restart never
    // accidentally reuses the previous process. A successor is not ours to stop.
    let path = socket_path()?;
    let before = fs::symlink_metadata(&path).map_err(|_| "unavailable")?;
    let response = receive(&mut open(req)?)?;
    let until = Instant::now() + Duration::from_secs(6);
    loop {
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(response),
            Ok(now) if (now.dev(), now.ino()) != (before.dev(), before.ino()) => {
                return Ok(response);
            }
            _ if Instant::now() >= until => return Err("stop_timeout".into()),
            _ => thread::sleep(Duration::from_millis(25)),
        }
    }
}

pub fn subscribe(room: &str) -> Result<impl Iterator<Item = Result<Value, String>>, String> {
    let mut input = open(&json!({"op":"subscribe","room":room}))?;
    // Establish the subscription *before* requesting a tail snapshot, avoiding
    // the gap where a message could arrive before the server attached it.
    let mut first = Some(receive(&mut input)?);
    let mut ended = false;
    Ok(std::iter::from_fn(move || {
        if ended {
            return None;
        }
        let item = first.take().map_or_else(|| receive(&mut input), Ok);
        ended = item.is_err() || item.as_ref().is_ok_and(|x| x["state"] == "stopping");
        Some(item)
    }))
}

pub fn ensure(executable: &Path) -> Result<(), String> {
    let status = || request(&json!({"op":"status"}));
    match status() {
        Ok(_) => return Ok(()),
        Err(e) if e == "unavailable" || e == "disconnected" => (),
        Err(e) => return Err(e),
    }
    if !executable.is_absolute() {
        return Err("invalid_executable".into());
    }
    let spawn = || {
        Command::new(executable)
            .args(["daemon", "run"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
    };
    let mut child = launch_until_ready(spawn, || status().is_ok())?;
    // A desktop parent can outlive the restarted daemon; reap it then.
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn launch_until_ready(
    mut spawn: impl FnMut() -> io::Result<Child>,
    ready: impl Fn() -> bool,
) -> Result<Child, String> {
    let until = Instant::now() + Duration::from_secs(8);
    let mut child = spawn().map_err(|_| "daemon_start_failed")?;
    while Instant::now() < until {
        if ready() {
            return Ok(child);
        }
        match child.try_wait() {
            Ok(None) => thread::sleep(Duration::from_millis(35)),
            // A clean exit before readiness may mean another daemon held the
            // owner lock. Its socket can disappear slightly before that lock
            // is released. Retry a clean contender, never a failed process.
            Ok(Some(exit)) if exit.success() => {
                thread::sleep(Duration::from_millis(35));
                if Instant::now() >= until {
                    break;
                }
                child = spawn().map_err(|_| "daemon_start_failed")?;
            }
            _ => break,
        }
    }
    Err("daemon_start_failed".into())
}

#[cfg(test)]
mod launch_tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn clean_contender_exit_retries_but_failure_does_not() {
        let launches = Cell::new(0);
        let mut started = launch_until_ready(
            || {
                launches.set(launches.get() + 1);
                Command::new("/bin/sh").args(["-c", "exit 0"]).spawn()
            },
            || launches.get() == 2,
        )
        .unwrap();
        assert!(started.wait().unwrap().success());
        assert_eq!(launches.get(), 2);

        launches.set(0);
        let failed = launch_until_ready(
            || {
                launches.set(launches.get() + 1);
                Command::new("/bin/sh").args(["-c", "exit 2"]).spawn()
            },
            || false,
        );
        assert_eq!(failed.unwrap_err(), "daemon_start_failed");
        assert_eq!(launches.get(), 1);
    }
}
