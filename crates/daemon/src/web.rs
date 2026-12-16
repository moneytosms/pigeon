//! Opt-in owner view for "pigeon web". The daemon serves immutable UI files
//! and forwards a bounded set of requests to the same private Unix socket.
//! The browser never receives a path to that socket or a provider login.
#[path = "view.rs"]
mod view;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    env, fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    os::unix::{fs::OpenOptionsExt, net::UnixStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const MAX_BODY: usize = 64 * 1024;

struct LocalView {
    host: String,
    secret: String,
    code: String,
    started: Instant,
    claimed: AtomicBool,
    revoked: AtomicBool,
    root: PathBuf,
    clients: AtomicUsize,
}

struct HttpRequest {
    method: String,
    target: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn parse(stream: &mut impl Read) -> Option<HttpRequest> {
    let mut reader = BufReader::new(stream);
    let mut size = 0;
    let mut line = || {
        let mut bytes = Vec::new();
        reader
            .by_ref()
            .take(4097)
            .read_until(b'\n', &mut bytes)
            .ok()?;
        size += bytes.len();
        if bytes.len() > 4096 || size > 16384 || !bytes.ends_with(b"\r\n") {
            return None;
        }
        bytes.truncate(bytes.len() - 2);
        if !bytes.iter().all(|b| b.is_ascii_graphic() || *b == b' ') {
            return None;
        }
        String::from_utf8(bytes).ok()
    };
    let start = line()?;
    let mut words = start.split(' ');
    let method = words.next()?.to_owned();
    let target = words.next()?.to_owned();
    if !matches!(method.as_str(), "GET" | "POST")
        || words.next()? != "HTTP/1.1"
        || words.next().is_some()
    {
        return None;
    }
    let mut headers = HashMap::new();
    loop {
        let next = line()?;
        if next.is_empty() {
            break;
        }
        let (key, value) = next.split_once(':')?;
        if key.is_empty()
            || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || headers
                .insert(key.to_ascii_lowercase(), value.trim().to_owned())
                .is_some()
        {
            return None;
        }
    }
    if headers.contains_key("transfer-encoding") {
        return None;
    }
    let length = match headers.get("content-length") {
        None => 0,
        Some(raw) if raw.bytes().all(|b| b.is_ascii_digit()) => raw.parse::<usize>().ok()?,
        _ => return None,
    };
    if length > MAX_BODY || (method == "GET" && length != 0) {
        return None;
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).ok()?;
    Some(HttpRequest {
        method,
        target,
        headers,
        body,
    })
}

fn verified(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.as_bytes()
            .iter()
            .zip(b.as_bytes())
            .fold(0u8, |n, (x, y)| n | (x ^ y))
            == 0
}

fn static_file(target: &str) -> Option<(&str, &'static str)> {
    match target {
        "/" | "/index.html" => Some(("index.html", "text/html; charset=utf-8")),
        "/pigeon.svg" => Some(("pigeon.svg", "image/svg+xml")),
        path => {
            let name = path.strip_prefix("/assets/")?;
            let (stem, extension) = name.rsplit_once('.')?;
            if stem.is_empty()
                || !stem
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                return None;
            }
            match extension {
                "js" => Some((&path[1..], "text/javascript; charset=utf-8")),
                "css" => Some((&path[1..], "text/css; charset=utf-8")),
                _ => None,
            }
        }
    }
}

fn route(
    view: &LocalView,
    req: HttpRequest,
    forward: impl FnOnce(&Value) -> Result<Value, String>,
) -> Option<(&'static str, Vec<u8>)> {
    let h = |key: &str| req.headers.get(key).map(String::as_str);
    let origin = format!("http://{}", view.host);
    // File-to-loopback navigation loads only the public entry document.
    // Requests with an Origin or for any private endpoint stay same-origin.
    let landing = req.method == "GET"
        && req.target == "/"
        && h("origin").is_none()
        && h("sec-fetch-mode") == Some("navigate")
        && h("sec-fetch-dest") == Some("document");
    if view.revoked.load(Ordering::Acquire)
        || h("host") != Some(view.host.as_str())
        || h("origin").is_some_and(|s| s != origin)
        || (!landing && h("sec-fetch-site").is_some_and(|s| !matches!(s, "none" | "same-origin")))
    {
        return None;
    }
    if req.method == "GET" {
        // Only public, bundled assets are bootstrapped without the fragment.
        let (relative, kind) = static_file(&req.target)?;
        let target = view.root.join(relative);
        if target.canonicalize().ok()? != target
            || fs::metadata(&target).ok()?.len() > 4 * 1024 * 1024
        {
            return None;
        }
        return Some((kind, fs::read(&target).ok()?));
    }
    if h("content-type") != Some("application/json") || h("origin") != Some(origin.as_str()) {
        return None;
    }
    let token = h("authorization")?.strip_prefix("Bearer ")?;
    // The code in the private launch file is short lived, single use and not
    // accepted by the API. The actual session key never appears in argv.
    if req.target == "/session"
        && view.started.elapsed() < Duration::from_secs(60)
        && verified(token, &view.code)
        && !view.claimed.swap(true, Ordering::AcqRel)
    {
        return Some((
            "application/json",
            serde_json::to_vec(&json!({"token":view.secret})).ok()?,
        ));
    }
    if req.target != "/api"
        || !view.claimed.load(Ordering::Acquire)
        || !verified(token, &view.secret)
    {
        return None;
    }
    let action: Value = serde_json::from_slice(&req.body).ok()?;
    if !view::allowed(&action) {
        return None;
    }
    let data = match forward(&action) {
        Ok(value) => json!({"ok":true,"data":value}),
        Err(e) => json!({"ok":false,"error":e}),
    };
    Some(("application/json", serde_json::to_vec(&data).ok()?))
}
fn handle(mut connection: TcpStream, view: &LocalView) -> io::Result<()> {
    connection.set_read_timeout(Some(Duration::from_secs(5)))?;
    connection.set_write_timeout(Some(Duration::from_secs(5)))?;
    let (status, kind, body) =
        match parse(&mut connection).and_then(|req| route(view, req, crate::ipc::request)) {
            Some((kind, body)) => ("200 OK", kind, body),
            None => ("403 Forbidden", "text/plain", Vec::new()),
        };
    write!(
        connection,
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nCross-Origin-Resource-Policy: same-origin\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: default-src 'none'; script-src 'self'; connect-src 'self'; style-src 'self'; img-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; worker-src 'none'\r\n\r\n",
        body.len()
    )?;
    connection.write_all(&body)
}
fn assets(executable: &Path) -> Result<PathBuf, String> {
    let web = executable
        .canonicalize()
        .map_err(|_| "web_assets_missing")?
        .with_file_name("pigeon-web");
    #[cfg(debug_assertions)]
    let web = if !web.exists() {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/desktop/dist-web")
    } else {
        web
    };
    if !web.join("index.html").is_file() {
        return Err("web_assets_missing".into());
    }
    web.canonicalize().map_err(|_| "web_assets_missing".into())
}

fn secret() -> Result<String, String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| "unavailable")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

// The OS opener sees only a random file name, not a bearer or launch code.
// The socket is inside the daemon's verified private (0700) data directory.
struct Launcher(PathBuf);
impl Drop for Launcher {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn launch_path(id: &str) -> Result<PathBuf, String> {
    Ok(crate::ipc::web_socket()?.with_file_name(format!("browser-{id}.html")))
}
fn launcher(path: PathBuf, host: &str, code: &str) -> Result<Launcher, String> {
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)
        .map_err(|_| "open_failed")?;
    let guard = Launcher(path);
    writeln!(file,r#"<!doctype html><meta name="referrer" content="no-referrer"><meta http-equiv="refresh" content="0;url=http://{host}/#{code}"><title>Opening Pigeon</title>"#).map_err(|_|"open_failed")?;
    Ok(guard)
}

// This function only runs in the authenticated local IPC handler. Keeping
// the local connection open is the lease: Ctrl-C, CLI exit and daemon stop
// all revoke the web view without polling a token or storing it on disk.
pub(crate) fn owner(lease: &mut UnixStream, stop: &AtomicBool) -> Result<(), String> {
    let root = assets(&env::current_exe().map_err(|_| "unavailable")?)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|_| "unavailable")?;
    listener.set_nonblocking(true).map_err(|_| "unavailable")?;
    lease
        .set_read_timeout(Some(Duration::from_millis(25)))
        .map_err(|_| "unavailable")?;
    let addr = listener.local_addr().map_err(|_| "unavailable")?;
    let state = Arc::new(LocalView {
        host: addr.to_string(),
        secret: secret()?,
        code: secret()?,
        started: Instant::now(),
        claimed: AtomicBool::new(false),
        revoked: AtomicBool::new(false),
        root,
        clients: AtomicUsize::new(0),
    });
    let launch_id = secret()?;
    let mut launch = Some(launcher(
        launch_path(&launch_id)?,
        &state.host,
        &state.code,
    )?);
    writeln!(
        lease,
        "{}",
        json!({"ok":true,"data":{"launcher":launch_id}})
    )
    .map_err(|_| "disconnected")?;
    while !stop.load(Ordering::Relaxed) {
        match lease.read(&mut [0]) {
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) => {}
            _ => break,
        }
        if state.claimed.load(Ordering::Acquire) {
            drop(launch.take());
        } else if state.started.elapsed() >= Duration::from_secs(60) {
            break;
        }
        for _ in 0..16 {
            let Ok((connection, _)) = listener.accept() else {
                break;
            };
            if connection.set_nonblocking(false).is_err() {
                continue;
            }
            if state.clients.fetch_add(1, Ordering::SeqCst) >= 16 {
                state.clients.fetch_sub(1, Ordering::SeqCst);
                continue;
            }
            let view = Arc::clone(&state);
            if thread::Builder::new()
                .spawn(move || {
                    let _ = handle(connection, &view);
                    view.clients.fetch_sub(1, Ordering::SeqCst);
                })
                .is_err()
            {
                state.clients.fetch_sub(1, Ordering::SeqCst);
            }
        }
    }
    state.revoked.store(true, Ordering::Release);
    Ok(())
}

// CLI side. Never accept a URL, program or option from the IPC peer.
pub fn serve() -> Result<(), String> {
    let mut socket = UnixStream::connect(crate::ipc::web_socket()?).map_err(|_| "unavailable")?;
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|_| "unavailable")?;
    socket
        .write_all(b"{\"op\":\"web_start\"}\n")
        .map_err(|_| "unavailable")?;
    let mut line = Vec::new();
    BufReader::new(&socket)
        .take(1024)
        .read_until(b'\n', &mut line)
        .map_err(|_| "unavailable")?;
    let res: Value = serde_json::from_slice(&line).map_err(|_| "unavailable")?;
    if res["error"] == "web_assets_missing" {
        return Err("web_assets_missing".into());
    }
    let data = &res["data"];
    let id = data["launcher"]
        .as_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("invalid_response")?;
    let path = launch_path(id)?;
    socket.set_read_timeout(None).map_err(|_| "unavailable")?;
    let opener = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "/usr/bin/xdg-open"
    };
    let mut child = Command::new(opener)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "open_failed")?;
    let cancel = socket.try_clone().map_err(|_| "unavailable")?;
    let launch = thread::spawn(move || {
        if !child.wait().is_ok_and(|result| result.success()) {
            eprintln!(
                "Could not open Pigeon. Check your default browser and run pigeon web again."
            );
            let _ = cancel.shutdown(std::net::Shutdown::Both);
        }
    });
    eprintln!("Opening Pigeon in your browser. Press Ctrl+C to close web access.");
    let _ = socket.read(&mut [0]);
    drop(launch);
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn view_invite_expiry_bounds_match_the_wire() {
        use pigeon_room_wire::{INVITE_MAX_SECS, INVITE_MIN_SECS};
        let invite = |n: u64| serde_json::json!({"op":"invite","expires":n});
        assert!(super::view::allowed(&invite(INVITE_MIN_SECS)));
        assert!(super::view::allowed(&invite(INVITE_MAX_SECS)));
        assert!(!super::view::allowed(&invite(INVITE_MIN_SECS - 1)));
        assert!(!super::view::allowed(&invite(INVITE_MAX_SECS + 1)));
    }

    use super::*;
    fn once(headers: &str, body: &str) -> bool {
        let view = LocalView {
            host: "127.0.0.1:8888".into(),
            secret: "random".into(),
            code: "bootstrap".into(),
            started: Instant::now(),
            claimed: AtomicBool::new(true),
            revoked: AtomicBool::new(false),
            root: PathBuf::new(),
            clients: AtomicUsize::new(0),
        };
        let request = format!(
            "POST /api HTTP/1.1\r\n{headers}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        parse(&mut request.as_bytes())
            .and_then(|r| route(&view, r, |_| Ok(json!({}))))
            .is_some()
    }
    #[test]
    fn owner_origin_and_secret_required() {
        let ok = "Host: 127.0.0.1:8888\r\nOrigin: http://127.0.0.1:8888\r\nAuthorization: Bearer random\r\n";
        let data = r#"{"op":"status"}"#;
        assert!(once(ok, data));
        for (a, b) in [
            ("random", "wrong"),
            ("Bearer ", "bearer "),
            ("Origin:", "Other:"),
            ("Host: 127", "Host: 128"),
            ("http://127", "http://128"),
            ("Authorization:", "Missing:"),
            (
                "Authorization:",
                "Transfer-Encoding: chunked\r\nAuthorization:",
            ),
        ] {
            assert!(!once(&ok.replace(a, b), data));
        }
        assert!(!once(&format!("{ok}{ok}"), data));
        assert!(!once(ok, r#"{"op":"stop"}"#));
        assert!(!once(ok, r#"{"op":"web_start"}"#));
        assert!(!once(
            ok,
            r#"{"op":"send","target":{"url":"https://example.org"}}"#
        ));
        assert!(!once(ok, &"a".repeat(MAX_BODY + 1)));
    }
    #[test]
    fn launcher_code_is_single_use_and_revoked_with_lease() {
        let view = LocalView {
            host: "127.0.0.1:8888".into(),
            secret: "session-key".into(),
            code: "launcher".into(),
            started: Instant::now(),
            claimed: AtomicBool::new(false),
            revoked: AtomicBool::new(false),
            root: PathBuf::new(),
            clients: AtomicUsize::new(0),
        };
        let call = |target: &str, key: &str| {
            let data = r#"{"op":"status"}"#;
            let text = format!(
                "POST /{target} HTTP/1.1\r\nHost: 127.0.0.1:8888\r\nOrigin: http://127.0.0.1:8888\r\nAuthorization: Bearer {key}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{data}",
                data.len()
            );
            parse(&mut text.as_bytes())
                .and_then(|req| route(&view, req, |_| Ok(json!({}))))
                .is_some()
        };
        assert!(!call("api", "session-key"));
        assert!(!call("session", "wrong"));
        assert!(call("session", "launcher"));
        assert!(!call("session", "launcher"));
        assert!(!call("api", "launcher"));
        assert!(call("api", "session-key"));
        view.revoked.store(true, Ordering::Release);
        assert!(!call("api", "session-key"));
    }
    #[test]
    fn launch_file_is_private_exclusive_and_ephemeral() {
        use std::os::unix::fs::PermissionsExt;
        let path = env::temp_dir().join(format!("pigeon-test-{}.html", secret().unwrap()));
        let launch = launcher(path.clone(), "127.0.0.1:8888", "one-use").unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(launcher(path.clone(), "127.0.0.1:8888", "ignored").is_err());
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains("127.0.0.1:8888/#one-use")
        );
        drop(launch);
        assert!(!path.exists());
    }
    #[test]
    fn assets_follow_the_executable_into_the_installed_bundle() {
        use std::os::unix::fs::symlink;
        let home = tempfile::tempdir().unwrap();
        let bundle = home.path().join("Pigeon.app/Contents/MacOS");
        let bin = home.path().join("bin");
        let web = bundle.join("pigeon-web");
        fs::create_dir_all(&web).unwrap();
        fs::create_dir(&bin).unwrap();
        fs::write(web.join("index.html"), "<title>fixture</title>").unwrap();
        fs::write(bundle.join("pigeon"), b"cli fixture").unwrap();
        symlink(bundle.join("pigeon"), bin.join("pigeon")).unwrap();
        assert_eq!(
            assets(&bin.join("pigeon")).unwrap(),
            web.canonicalize().unwrap()
        );
    }
    #[test]
    fn only_built_files() {
        for name in [
            "/../Cargo.toml",
            "/assets/../../main.js",
            "/assets/.env",
            "/assets/%2e.js",
            "/?token=abc",
            "/assets/script.js.map",
        ] {
            assert!(static_file(name).is_none());
        }
        assert!(static_file("/").is_some());
        assert!(static_file("/assets/main-ABCD.js").is_some());
    }
}
