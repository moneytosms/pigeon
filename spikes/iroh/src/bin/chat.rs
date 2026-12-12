//! Two-person human chat: local by default, Iroh relay by explicit opt-in.
//! No provider, webview, shell command or externally reachable listener.
#![forbid(unsafe_code)]

#[cfg(not(unix))]
fn main() -> std::process::ExitCode {
    eprintln!("Disposable chat requires Unix private-file permissions.");
    std::process::ExitCode::FAILURE
}

#[cfg(unix)]
fn main() -> std::process::ExitCode {
    local::start()
}

#[cfg(unix)]
mod local {
    mod tui;
    use pigeon_iroh_proof::{Chat, Delivery, Error, Guest, RelayRoute, Session};
    use std::{
        io::{self, BufRead, IsTerminal, Read},
        path::Path,
        process::ExitCode,
        time::Duration,
    };
    use tokio::{sync::mpsc, time::timeout};

    const USAGE: &str =
        "Usage: chat host [--relay HTTPS_ORIGIN] [--tui] | chat join [--relay HTTPS_ORIGIN] [--tui]
Default: two terminals on one trusted OS account, loopback only.
Optional: use the same trusted Iroh HTTPS origin on both devices.
No default relay or agents. Transfer only the private invite file securely.
Run host first. Use /leave to close and discard temporary state.";
    const HELP: &str = "Type a message and press Enter. Prefix a literal slash with //.
Commands: /help   /pending   /retry   /leave";
    const MAX_LINE: usize = 4096;
    type Input = mpsc::Receiver<Result<String, ()>>;
    type Outcome<T> = Result<T, &'static str>;

    // Keep blocking stdin outside the async runtime. Otherwise a terminal with
    // no input could block runtime shutdown long after a room has expired.
    fn input(limit: usize) -> (Input, std::thread::JoinHandle<()>) {
        let (tx, rx) = mpsc::channel(1);
        let reader = std::thread::spawn(move || {
            let mut stdin = io::stdin().lock();
            for _ in 0..limit {
                let Ok(Some(line)) = read(&mut stdin) else {
                    break;
                };
                if tx.blocking_send(line).is_err() {
                    break;
                }
            }
        });
        (rx, reader)
    }

    fn read(stdin: &mut impl BufRead) -> io::Result<Option<Result<String, ()>>> {
        let mut bytes = Vec::new();
        let limit = MAX_LINE + 2;
        if stdin.take(limit as u64).read_until(b'\n', &mut bytes)? == 0 {
            return Ok(None);
        }
        if bytes.last() == Some(&b'\n') {
            bytes.pop();
            if bytes.last() == Some(&b'\r') {
                bytes.pop();
            }
        } else if bytes.len() == limit {
            // Never allow the tail of an oversized paste to become a command.
            stdin.skip_until(b'\n')?;
            return Ok(Some(Err(())));
        }
        let text = String::from_utf8(bytes)
            .ok()
            .filter(|s| s.len() <= MAX_LINE && !s.chars().any(char::is_control));
        Ok(Some(text.ok_or(())))
    }

    fn pin(value: &str) -> bool {
        value.len() == 64
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }

    async fn host(lines: &mut Input, route: Option<RelayRoute>) -> Outcome<Chat> {
        let relayed = route.is_some();
        let session = match route {
            None => Session::host().await,
            Some(r) => Session::host_relay_file(r).await,
        }
        .map_err(|_| "Could not open the room. Check the transport.")?;
        let path = session
            .invite_path()
            .to_str()
            .filter(|s| !s.chars().any(char::is_control) && s.escape_debug().to_string() == *s)
            .ok_or("Use a temporary directory with a printable path.")?;
        println!("Private invite file: {path}");
        println!("Host public pin: {}", session.pin());
        if relayed {
            println!(
                "Privately transfer the invite file to the guest (mode 0600). Compare pins independently. Invite expires in 2 minutes."
            );
        } else {
            println!(
                "Run chat join in the other terminal. Share the path privately, then verify both pins independently. Invite expires in 2 minutes."
            );
        }
        let pending = session
            .review()
            .await
            .map_err(|_| "No valid request. Start a new host session.")?;
        // Do not print the expected response here: compare against the other
        // person's independently obtained full pin, not the connection itself.
        println!(
            "Guest waiting. Enter /approve GUEST_PIN from their terminal within 20 seconds. Any other answer declines."
        );
        let answer = timeout(Duration::from_secs(20), lines.recv()).await;
        let confirmed = match &answer {
            Ok(Some(Ok(line))) => line
                .strip_prefix("/approve ")
                .filter(|s| pin(s) && *s == pending.pin()),
            _ => None,
        };
        if let Some(expected) = confirmed {
            pending
                .approve(expected)
                .await
                .map_err(|_| "Could not complete approved admission.")
        } else {
            let _ = pending.decline().await;
            Err("Declined. No guest admitted.")
        }
    }

    async fn join(lines: &mut Input, route: Option<RelayRoute>) -> Outcome<Chat> {
        let relayed = route.is_some();
        let guest = match route {
            None => Guest::new().await,
            Some(r) => Guest::new_relay(r).await,
        }
        .map_err(|_| "Could not prepare identity. Check the transport.")?;
        println!("Guest public pin: {}", guest.pin());
        if relayed {
            println!(
                "Verify this pin separately. Paste the local path to the private invite file, NOT its contents. Delete the file after joining."
            );
        } else {
            println!("Give this pin to the host for approval. Paste the private invite file path:");
        }
        let Some(Ok(path)) = lines.recv().await else {
            return Err("No invitation path.");
        };
        if !Path::new(&path).is_absolute() {
            return Err("Use the absolute path to the invitation file.");
        }
        println!("Paste the host public pin from their terminal:");
        let Some(Ok(owner)) = lines.recv().await else {
            return Err("No host pin.");
        };
        if !pin(&owner) {
            return Err("Expected the full 64-character lowercase host pin.");
        }
        println!("Waiting for host approval.");
        guest
            .join(Path::new(&path), &owner)
            .await
            .map_err(|_| "Could not join. Check the invite, pin and host approval.")
    }

    async fn talk(chat: &mut Chat, lines: &mut Input, peer: &str) -> Outcome<()> {
        println!("Room open · You and {peer} · #general");
        println!("{HELP}");
        if peer == "Guest" {
            println!(
                "Host only: /revoke closes this room locally and invalidates the guest lease."
            );
        }
        loop {
            tokio::select! {
                incoming = chat.receive() => {
                    let text = incoming.map_err(|_| "Room closed, expired or disconnected.")?;
                    // Never interpret a peer's message as a slash command or ANSI.
                    println!("{peer}: {}", text.escape_debug());
                }
                line = lines.recv() => {
                    let Some(line) = line else { return Ok(()) };
                    let Ok(line) = line else {
                        println!("Use one line of text up to 4096 bytes, without control characters.");
                        continue;
                    };
                    match line.as_str() {
                        "/leave" | "/quit" => return Ok(()),
                        "/revoke" if peer == "Guest" => {
                            chat.revoke().map_err(|_| "Revocation failed. Closing locally.")?;
                            println!("Guest revoked locally. This does not erase their copy.");
                            return Ok(());
                        }
                        "/help" => println!("{HELP}"),
                        "/pending" => println!("Awaiting receipt: {}", chat.pending().map_err(|_| "Queue unavailable.")?),
                        "/retry" => println!("Confirmed on retry: {}", chat.retry().await.map_err(|_| "Retry failed.")?),
                        s if s.starts_with('/') && !s.starts_with("//") => println!("{HELP}"),
                        s if s.trim().is_empty() => continue,
                        s => match chat.send(s.strip_prefix('/').unwrap_or(s)).await {
                            Ok(Delivery::Delivered) => println!("Delivered."),
                            Ok(Delivery::Queued) => println!("No receipt yet. Use /retry before leaving."),
                            Err(Error::Full) => println!("Queue or room full. Try /pending and /retry."),
                            Err(Error::Invalid) => println!("Unsupported text. Send one line without control or direction markers."),
                            Err(_) => return Err("Message could not be sent. Room stopped."),
                        },
                    }
                }
            }
        }
    }

    async fn run() -> Outcome<()> {
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        let (args, interactive) = match args.as_slice() {
            [rest @ .., flag] if flag == "--tui" => (rest, true),
            other => (other, false),
        };
        let (args, route) = match args {
            [cmd, flag, origin] if flag == "--relay" => {
                let origin = origin.to_str().ok_or(USAGE)?;
                let route = RelayRoute::parse(origin).map_err(|_| "Expected an approved HTTPS relay origin, without a path or trailing slash.")?;
                (std::slice::from_ref(cmd), Some(route))
            }
            other => (other, None),
        };
        if interactive && !(io::stdin().is_terminal() && io::stdout().is_terminal()) {
            return Err("--tui needs an interactive terminal. Omit --tui for plain mode.");
        }
        let is_host = match args {
            [cmd] if cmd == "host" => true,
            [cmd] if cmd == "join" => false,
            [cmd] if cmd == "--help" || cmd == "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            _ => return Err(USAGE),
        };
        if route.is_some() {
            println!("People only · Iroh relay only · renews while both peers stay connected");
            println!(
                "The relay sees IP and traffic metadata. Peer receipts can be memory-only. Use /leave for cleanup."
            );
        } else {
            println!("People only · same computer and OS account · renews while both peers stay connected");
            println!("Temporary local storage. Use /leave for cleanup. No agents or public relay.");
        }
        // Do not race the terminal reader after the admission handoff.
        let (mut lines, reader) = input(match (interactive, is_host) {
            (false, _) => usize::MAX,
            (true, true) => 1,
            (true, false) => 2,
        });
        let admission = async {
            if is_host {
                host(&mut lines, route).await
            } else {
                timeout(Duration::from_secs(150), join(&mut lines, route))
                    .await
                    .map_err(|_| "Join timed out.")?
            }
        };
        let mut chat = tokio::select! {
            ready = admission => ready?,
            _ = tokio::signal::ctrl_c() => return Ok(()),
        };
        let peer = if is_host { "Guest" } else { "Host" };
        let result = tokio::select! {
            result = async {
                if interactive { reader.join().map_err(|_|"Terminal input failed.")?; tui::run(&mut chat, peer).await }
                else { talk(&mut chat, &mut lines, peer).await }
            } => result,
            _ = tokio::signal::ctrl_c() => Ok(()),
        };
        if chat.pending().is_ok_and(|count| count != 0) {
            println!("Unconfirmed deliveries will be discarded.");
        }
        chat.close().await;
        result
    }

    #[tokio::main(flavor = "current_thread")]
    pub(super) async fn start() -> ExitCode {
        match run().await {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                eprintln!("{message}");
                ExitCode::FAILURE
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn text_and_pins_are_bounded_and_overlong_pastes_cannot_issue_commands() {
            let data = format!(
                "{}//leave\nhello\r\n{}\r\n",
                "a".repeat(MAX_LINE + 2),
                "b".repeat(MAX_LINE)
            );
            let mut bytes = data.as_bytes();
            assert_eq!(read(&mut bytes).unwrap(), Some(Err(())));
            assert_eq!(read(&mut bytes).unwrap(), Some(Ok("hello".into())));
            assert_eq!(read(&mut bytes).unwrap(), Some(Ok("b".repeat(MAX_LINE))));
            assert_eq!(read(&mut bytes).unwrap(), None);
            for mut bad in [&b"ab\x1b[31m"[..], b"\xff", b"foo\rbar"] {
                assert_eq!(read(&mut bad).unwrap(), Some(Err(())));
            }
            assert!(pin(&"a3".repeat(32)));
            assert!(!pin(&"a3".repeat(31)));
            assert!(!pin(&"A3".repeat(32)));
            assert!(!pin(&"g".repeat(64)));
        }
    }
}
