#![forbid(unsafe_code)]
use pigeon_daemon::{Channel, Error, Id, LocalSession, MAX_TEXT, Message, history};
use std::{
    io::{self, BufRead, Read, Write},
    path::Path,
    process::ExitCode,
    sync::mpsc::{self, RecvTimeoutError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const HELP: &str = "/switch general|frontend|backend|integration   /recent   /search WORDS   /quit\nType a message to save locally. Start with // to send a literal slash.";
const USAGE: &str = "pigeon demo | pigeon local PRIVATE_DIR | pigeon history PRIVATE_DIR ROOM_ID CHANNEL | pigeon snapshot PRIVATE_DIR ROOM_ID CHANNEL (pipe only) | pigeon forget-local PRIVATE_DIR ROOM_ID --confirm ROOM_ID";
fn channel(name: &str) -> Option<Channel> {
    Channel::ALL.into_iter().find(|c| c.name() == name)
}
fn show(messages: Vec<Message>) {
    if messages.is_empty() {
        println!("No local messages.");
    }
    for m in messages {
        // Escape C0/C1, direction overrides and line breaks before writing user data.
        println!("[{}] {}", m.lamport, m.body.escape_debug());
    }
}
fn parse_id(input: &str) -> Option<Id> {
    if input.len() != 32 || !input.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut id = [0; 16];
    for (i, b) in id.iter_mut().enumerate() {
        *b = u8::from_str_radix(&input[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(id)
}
fn command(session: &mut LocalSession, current: &mut Channel, line: &str) -> Result<(), Error> {
    match line {
        "/recent" => show(session.recent(*current)?),
        "/help" => println!("{HELP}"),
        _ if line.starts_with("/search ") => show(session.search(*current, line[8..].trim())?),
        _ if line.starts_with("/switch ") => {
            *current = channel(line[8..].trim()).ok_or(Error::Rejected)?;
            println!("#{}", current.name());
            show(session.recent(*current)?)
        }
        _ if line.starts_with('/') && !line.starts_with("//") => println!("{HELP}"),
        _ => {
            session.send(*current, line.strip_prefix('/').unwrap_or(line).to_owned())?;
            println!("Saved #{}", current.name());
        }
    }
    Ok(())
}
// Never let a pasted or piped line grow without bound or be split into commands.
fn read_line(input: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = Vec::new();
    let cap = MAX_TEXT + 3;
    if input.take(cap as u64).read_until(b'\n', &mut line)? == 0 {
        return Ok(None);
    }
    if line.len() == cap && !line.ends_with(b"\n") {
        input.skip_until(b'\n')?;
        return Ok(Some(String::new()));
    }
    if line.ends_with(b"\n") {
        line.pop();
        if line.ends_with(b"\r") {
            line.pop();
        }
    }
    Ok(Some(String::from_utf8(line).unwrap_or_default()))
}
fn run(dir: &Path) -> Result<(), String> {
    let mut session = LocalSession::start(dir).map_err(|e| {
        format!("Cannot start: {e:?}. Use a private directory under a trusted parent (0700).")
    })?;
    let id = session.room_id().map(|b| format!("{b:02x}")).concat();
    println!(
        "Room {id}\nLocal only. No network or agents. Plaintext SQLite. One hour, fresh identity per run.\n{HELP}\n#general"
    );
    let mut current = Channel::General;
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        loop {
            match read_line(&mut input) {
                Ok(None) => break,
                Ok(Some(line)) => {
                    if tx.send(Ok(line)).is_err() {
                        break;
                    }
                }
                Err(_) => {
                    let _ = tx.send(Err("Cannot read input"));
                    break;
                }
            }
        }
    });
    let interval = Duration::from_secs(10);
    let mut last = Instant::now();
    loop {
        if last.elapsed() >= interval {
            session
                .tick()
                .map_err(|e| format!("Local room stopped: {e:?}"))?;
            last = Instant::now();
        }
        match rx.recv_timeout(interval.saturating_sub(last.elapsed())) {
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Ok(result) => {
                let line = result?;
                if line == "/quit" {
                    return Ok(());
                }
                if let Err(err) = command(&mut session, &mut current, &line) {
                    eprintln!("Not applied: {err:?}");
                }
            }
        }
    }
}
fn execute() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [cmd] if cmd == "demo" => {
            let temp = tempfile::tempdir().map_err(|_| "Cannot create temporary directory")?;
            println!("Temporary demo. Local history discarded on normal exit.");
            let result = run(&temp.path().join("state"));
            temp.close()
                .map_err(|_| "Temporary storage cleanup failed")?;
            result
        }
        [cmd, path] if cmd == "local" => run(Path::new(path)),
        [cmd, path, id, name] if cmd == "history" || cmd == "snapshot" => {
            let id = id.to_str().and_then(parse_id).ok_or(USAGE)?;
            let ch = name.to_str().and_then(channel).ok_or(USAGE)?;
            if !Path::new(path).join("pigeon.sqlite").is_file() {
                return Err("No local database".into());
            }
            if cmd == "snapshot" {
                if !pigeon_snapshot::is_pipe(&io::stdout()) {
                    return Err(
                        "Pipe the snapshot directly to pigeon-desktop-preview --snapshot".into(),
                    );
                }
                let (expires, rows) = pigeon_daemon::preview(Path::new(path), id, ch)
                    .map_err(|_| "Cannot open this local preview")?;
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(|_| "Clock unavailable")?
                    .as_secs();
                let bytes =
                    pigeon_snapshot::Snapshot::recent(ch.name(), expires, rows.into_iter(), now)
                        .and_then(|v| v.encode())
                        .map_err(|_| "Cannot prepare snapshot")?;
                let mut out = io::stdout().lock();
                return out
                    .write_all(&bytes)
                    .and_then(|_| out.flush())
                    .map_err(|_| "Cannot write snapshot".into());
            }
            show(history(Path::new(path), id, ch).map_err(|e| format!("Cannot read: {e:?}"))?);
            Ok(())
        }
        [cmd, path, id, flag, confirmation] if cmd == "forget-local" && flag == "--confirm" => {
            let exact = |s: &std::ffi::OsStr| {
                s.to_str()
                    .filter(|text| !text.bytes().any(|b| b.is_ascii_uppercase()))
                    .and_then(parse_id)
            };
            let room = exact(id).ok_or(USAGE)?;
            let check = exact(confirmation).ok_or(USAGE)?;
            if room != check {
                return Err("Room IDs differ. Nothing removed.".into());
            }
            pigeon_daemon::forget_local(Path::new(path), room, check).map_err(
                |_| "Cannot remove this local preview. Check the directory and room ID.",
            )?;
            println!("Removed one local preview and its messages. Other copies may remain.");
            Ok(())
        }
        [cmd] if cmd == "--help" => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}
#[cfg(unix)]
mod board;
#[cfg(unix)]
mod commands;
#[cfg(unix)]
mod help;
#[cfg(unix)]
mod terminal;
#[cfg(unix)]
mod usage;
#[cfg(unix)]
mod watch;

fn main() -> ExitCode {
    #[cfg(unix)]
    if !matches!(
        std::env::args_os()
            .nth(1)
            .as_deref()
            .and_then(|s| s.to_str()),
        Some("demo" | "local" | "history" | "snapshot" | "forget-local")
    ) {
        let args = std::env::args_os()
            .skip(1)
            .map(|v| v.into_string())
            .collect::<Result<Vec<_>, _>>();
        return match args {
            Ok(args) => commands::main(args),
            Err(_) => {
                eprintln!("pigeon: invalid UTF-8");
                ExitCode::from(2)
            }
        };
    }
    match execute() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
