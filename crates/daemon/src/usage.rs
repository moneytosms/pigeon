//! Owner-only usage and stats (#75). Off until the owner turns it on. Reads
//! the Claude Code and Codex transcripts, Antigravity conversation files and
//! the OpenCode database already on this machine, read only,
//! and keeps only token counts, model names and times in memory. An optional
//! loopback OTLP receiver takes Claude Code's own metrics. No model is called,
//! nothing is sent to a room. The optional quota check uses the signed-in
//! Antigravity CLI to request account limits and reads local Orca quota data.
use pigeon_usage::{Limit, Options, Record, antigravity, claude, codex, opencode, otel};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    env, fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

type Out<T> = Result<T, String>;

const KEEP_SECS: u64 = 92 * 86_400;
const MAX_FILES: usize = 4000;
const MAX_DEPTH: usize = 6;
const MAX_LINE: usize = 4 * 1024 * 1024;
const MAX_READ_PER_SCAN: u64 = 512 * 1024 * 1024;
const RESCAN: Duration = Duration::from_secs(60);
const MAX_SETTINGS: u64 = 64 * 1024;
const MAX_OTEL_STATE: u64 = 4 * 1024 * 1024;
const MAX_OTEL_BODY: usize = 1024 * 1024;
pub const DEFAULT_OTEL_PORT: u16 = 4319;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    pub claude: bool,
    pub codex: bool,
    pub antigravity: bool,
    pub opencode: bool,
    pub limit_alert: u64,
    pub otel: bool,
    pub otel_port: u16,
    pub otel_token: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            claude: true,
            codex: true,
            antigravity: true,
            opencode: true,
            limit_alert: 80,
            otel: false,
            otel_port: DEFAULT_OTEL_PORT,
            otel_token: String::new(),
        }
    }
}

#[derive(Default)]
struct FileScan {
    len: u64,
    mtime: i64,
    ino: u64,
    offset: u64,
    codex: codex::State,
    records: Vec<Record>,
    limits: Vec<Limit>,
}

/// A SQLite file another agent writes: re-read whole when it or its WAL
/// changes.
#[derive(Default)]
struct DbScan {
    seen: (i64, i64, u64),
    records: Vec<Record>,
}

#[derive(Default)]
struct Scan {
    files: HashMap<PathBuf, FileScan>,
    dbs: HashMap<PathBuf, DbScan>,
    quotas: crate::provider::quotas::Snapshot,
    at: Option<Instant>,
    truncated: bool,
}

static SCAN: Mutex<Option<Scan>> = Mutex::new(None);
static EDIT: Mutex<()> = Mutex::new(());
static OTEL: Mutex<Option<otel::Store>> = Mutex::new(None);
/// Bumped to stop the running receiver; it checks between connections.
static OTEL_GEN: AtomicU64 = AtomicU64::new(0);

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn settings_path(home: &Path) -> PathBuf {
    home.join("usage.json")
}
fn otel_path(home: &Path) -> PathBuf {
    home.join("usage-otel.json")
}

/// Reads an owner-only regular file. Anything else reads as missing.
fn read_private(path: &Path, max: u64) -> Option<Vec<u8>> {
    let info = fs::symlink_metadata(path).ok()?;
    if !info.is_file() || info.mode() & 0o077 != 0 || info.len() > max {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(max + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= max).then_some(bytes)
}

fn write_private(path: &Path, bytes: &[u8]) -> Out<()> {
    let mut random = [0_u8; 8];
    getrandom::fill(&mut random).map_err(|_| "usage_unavailable")?;
    let staged = path.with_extension(format!(
        "{}.tmp",
        random.map(|b| format!("{b:02x}")).join("")
    ));
    let persist = || -> std::io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&staged)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&staged, path)
    };
    persist().map_err(|_| {
        let _ = fs::remove_file(&staged);
        "usage_unavailable".to_string()
    })
}

pub fn settings(home: &Path) -> Settings {
    read_private(&settings_path(home), MAX_SETTINGS)
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn token() -> Out<String> {
    let mut random = [0_u8; 24];
    getrandom::fill(&mut random).map_err(|_| "usage_unavailable")?;
    Ok(random.map(|b| format!("{b:02x}")).join(""))
}

fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

fn absolute(value: Option<std::ffi::OsString>) -> Option<PathBuf> {
    value.map(PathBuf::from).filter(|p| p.is_absolute())
}

/// Where Claude Code keeps transcripts: `CLAUDE_CONFIG_DIR` (a comma list) or
/// the two default config folders.
fn claude_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = env::var("CLAUDE_CONFIG_DIR")
        .ok()
        .map(|v| {
            v.split(',')
                .map(|s| PathBuf::from(s.trim()))
                .filter(|p| p.is_absolute())
                .collect()
        })
        .unwrap_or_default();
    if roots.is_empty()
        && let Some(home) = home_dir()
    {
        roots.push(home.join(".claude"));
        roots.push(home.join(".config/claude"));
    }
    roots.into_iter().map(|r| r.join("projects")).collect()
}

/// OpenCode's database: `$XDG_DATA_HOME/opencode/opencode.db`, else under
/// `~/.local/share`.
fn opencode_db() -> Option<PathBuf> {
    absolute(env::var_os("XDG_DATA_HOME"))
        .or_else(|| home_dir().map(|h| h.join(".local/share")))
        .map(|d| d.join("opencode/opencode.db"))
}

/// Antigravity's per-conversation databases.
fn antigravity_dbs(cutoff: u64, out: &mut Vec<PathBuf>) {
    let Some(dir) = home_dir().map(|h| h.join(".gemini/antigravity/conversations")) else {
        return;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let path = e.path();
        if out.len() < MAX_FILES
            && path.extension().is_some_and(|x| x == "db")
            && e.file_type().is_ok_and(|t| t.is_file())
            && {
                let (db, wal, _) = changed(&path);
                db.max(wal) >= cutoff as i64
            }
        {
            out.push(path);
        }
    }
}

/// Modification times of a database and its WAL, plus the WAL's length.
fn changed(path: &Path) -> (i64, i64, u64) {
    let wal = PathBuf::from(format!("{}-wal", path.display()));
    let db = fs::metadata(path).map(|m| m.mtime()).unwrap_or(0);
    let (wt, wl) = fs::metadata(wal)
        .map(|m| (m.mtime(), m.len()))
        .unwrap_or((0, 0));
    (db, wt, wl)
}

fn codex_roots() -> Vec<PathBuf> {
    let Some(base) =
        absolute(env::var_os("CODEX_HOME")).or_else(|| home_dir().map(|h| h.join(".codex")))
    else {
        return Vec::new();
    };
    vec![base.join("sessions"), base.join("archived_sessions")]
}

/// Recent `.jsonl` files under `root`, without following links.
fn walk(root: &Path, cutoff: u64, codex: bool, out: &mut Vec<(PathBuf, bool)>) {
    let mut stack = vec![(root.to_path_buf(), 0_usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if out.len() >= MAX_FILES {
                return;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() && depth < MAX_DEPTH {
                stack.push((path, depth + 1));
            } else if kind.is_file()
                && path.extension().is_some_and(|e| e == "jsonl")
                && (!codex
                    || path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("rollout-")))
                && entry
                    .metadata()
                    .is_ok_and(|m| m.mtime() >= 0 && m.mtime() as u64 >= cutoff)
            {
                out.push((path, codex));
            }
        }
    }
}

/// Reads whatever was appended since the last scan, complete lines only.
fn read_file(path: &Path, codex_file: bool, scan: &mut FileScan, budget: &mut u64) {
    let Ok(file) = fs::File::open(path) else {
        return;
    };
    let Ok(meta) = file.metadata() else {
        return;
    };
    if meta.ino() != scan.ino || meta.len() < scan.offset {
        *scan = FileScan {
            ino: meta.ino(),
            ..FileScan::default()
        };
    }
    if meta.len() == scan.len && meta.mtime() == scan.mtime {
        return;
    }
    let mut reader = BufReader::new(file);
    if reader.seek(SeekFrom::Start(scan.offset)).is_err() {
        return;
    }
    let mut line = Vec::new();
    loop {
        line.clear();
        let Ok(n) = (&mut reader)
            .take(MAX_LINE as u64 + 1)
            .read_until(b'\n', &mut line)
        else {
            return;
        };
        if n == 0 {
            // Read to the end: skip this file until it changes again.
            scan.len = meta.len();
            scan.mtime = meta.mtime();
            return;
        }
        if *budget < n as u64 {
            return; // resume here on the next scan
        }
        if line.last() != Some(&b'\n') {
            if n > MAX_LINE {
                // An overlong line: skip to its end and move on.
                scan.offset += n as u64;
                *budget -= n as u64;
                let mut rest = Vec::new();
                let skipped = reader.read_until(b'\n', &mut rest).unwrap_or(0);
                scan.offset += skipped as u64;
                continue;
            }
            return; // still being written
        }
        scan.offset += n as u64;
        *budget -= n as u64;
        if codex_file {
            codex::parse_line(&mut scan.codex, &line, &mut scan.records, &mut scan.limits);
        } else if let Some(record) = claude::parse_line(&line) {
            scan.records.push(record);
        }
    }
}

fn rescan(s: &Settings, scan: &mut Scan, at: u64) {
    let cutoff = at.saturating_sub(KEEP_SECS);
    let mut files = Vec::new();
    if s.claude {
        for root in claude_roots() {
            walk(&root, cutoff, false, &mut files);
        }
    }
    if s.codex {
        for root in codex_roots() {
            walk(&root, cutoff, true, &mut files);
        }
    }
    let mut dbs: Vec<(PathBuf, bool)> = Vec::new();
    if s.opencode
        && let Some(p) = opencode_db().filter(|p| p.is_file())
    {
        dbs.push((p, true));
    }
    if s.antigravity {
        let mut found = Vec::new();
        antigravity_dbs(cutoff, &mut found);
        dbs.extend(found.into_iter().map(|p| (p, false)));
    }
    scan.dbs.retain(|p, _| dbs.iter().any(|(d, _)| d == p));
    for (path, is_opencode) in &dbs {
        let seen = changed(path);
        let entry = scan.dbs.entry(path.clone()).or_default();
        if entry.seen != seen {
            entry.seen = seen;
            entry.records = if *is_opencode {
                opencode::read(path, cutoff)
            } else {
                antigravity::read(path, cutoff)
            };
        }
        entry.records.retain(|r| r.at >= cutoff);
    }
    scan.truncated = files.len() >= MAX_FILES || dbs.len() >= MAX_FILES;
    let keep: std::collections::HashSet<&PathBuf> = files.iter().map(|(p, _)| p).collect();
    scan.files.retain(|p, _| keep.contains(p));
    // One budget per provider, so a large Claude history can't starve Codex.
    let mut budgets = [MAX_READ_PER_SCAN; 2];
    for (path, codex_file) in &files {
        let entry = scan.files.entry(path.clone()).or_default();
        read_file(path, *codex_file, entry, &mut budgets[*codex_file as usize]);
        entry.records.retain(|r| r.at >= cutoff);
        if let Some(last) = entry.limits.last().cloned() {
            entry
                .limits
                .retain(|l| l.window_minutes != last.window_minutes);
            entry.limits.push(last);
        }
    }
    scan.at = Some(Instant::now());
}

fn otel_store(home: &Path) -> std::sync::MutexGuard<'static, Option<otel::Store>> {
    let mut guard = OTEL.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(
            read_private(&otel_path(home), MAX_OTEL_STATE)
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default(),
        );
    }
    guard
}

fn report(home: &Path, req: &Value) -> Out<Value> {
    let s = settings(home);
    if !s.enabled {
        return Ok(json!({"enabled":false,"settings":public(&s)}));
    }
    let offset = match req.get("offset") {
        None => 0,
        Some(v) => v
            .as_i64()
            .filter(|o| o.abs() <= 14 * 3600)
            .ok_or("invalid_request")?,
    };
    let days = match req.get("days") {
        None => 14,
        Some(v) => v
            .as_u64()
            .filter(|d| (1..=30).contains(d))
            .ok_or("invalid_request")? as u32,
    };
    let range = match req.get("range") {
        None => None,
        Some(Value::String(v)) if ["24h", "7d", "30d", "90d"].contains(&v.as_str()) => {
            Some(v.as_str())
        }
        Some(_) => return Err("invalid_request".into()),
    };
    let provider = match req.get("provider") {
        None => None,
        Some(Value::String(v)) if v == "claude" => Some(pigeon_usage::Provider::Claude),
        Some(Value::String(v)) if v == "codex" => Some(pigeon_usage::Provider::Codex),
        Some(Value::String(v)) if v == "antigravity" => Some(pigeon_usage::Provider::Antigravity),
        Some(Value::String(v)) if v == "opencode" => Some(pigeon_usage::Provider::OpenCode),
        Some(_) => return Err("invalid_request".into()),
    };
    let at = now();
    let quotas = (req["quotas"] == true).then(|| crate::provider::quotas::snapshot(&s, at));
    let mut guard = SCAN.lock().map_err(|_| "usage_unavailable")?;
    // A provider may have been disabled during the CLI check.
    if quotas.is_some() && settings(home) != s {
        return Err("usage_settings_changed".into());
    }
    let scan = guard.get_or_insert_with(Scan::default);
    if scan.at.is_none_or(|t| t.elapsed() >= RESCAN) || req["refresh"] == true {
        rescan(&s, scan, at);
    }
    let records: Vec<Record> = scan
        .files
        .values()
        .flat_map(|f| f.records.iter().cloned())
        .chain(scan.dbs.values().flat_map(|d| d.records.iter().cloned()))
        .collect();
    if let Some(snapshot) = quotas {
        scan.quotas = snapshot;
    }
    let signed_in = scan.quotas.signed_in.clone();
    let limits: Vec<Limit> = scan
        .files
        .values()
        .flat_map(|f| f.limits.iter().cloned())
        .chain(
            scan.quotas
                .limits
                .iter()
                .filter(|l| l.resets_at == 0 || l.resets_at > at)
                .cloned(),
        )
        .collect();
    let files = scan.files.len() + scan.dbs.len();
    let truncated = scan.truncated;
    drop(guard);
    let mut records = records;
    pigeon_usage::dedupe(&mut records);
    let built = pigeon_usage::build(
        &records,
        &limits,
        Options {
            now: at,
            offset,
            days,
            limit_alert: s.limit_alert as f64,
        },
    );
    let asks = crate::asks::request(home, &json!({"op":"ask_stats"})).unwrap_or(Value::Null);
    let otel = if s.otel {
        let guard = otel_store(home);
        let store = guard.as_ref().cloned().unwrap_or_default();
        let day = at.saturating_sub(at.saturating_add_signed(offset) % 86_400);
        json!({"today":store.totals(day),"week":store.totals(at.saturating_sub(7 * 86_400)),
            "last":store.hours.keys().next_back().map(|h| h * 3600)})
    } else {
        Value::Null
    };
    let mut out = serde_json::to_value(built).map_err(|_| "usage_unavailable")?;
    if let Some(name) = range {
        out["range"] = serde_json::to_value(pigeon_usage::build_range(
            &records, at, offset, name, provider,
        ))
        .map_err(|_| "usage_unavailable")?;
    }
    out["enabled"] = json!(true);
    out["signed_in"] = json!(signed_in);
    out["settings"] = public(&s);
    out["asks"] = asks;
    out["otel"] = otel;
    out["files"] = json!(files);
    out["truncated"] = json!(truncated);
    out["generated_at"] = json!(at);
    Ok(out)
}

type SessionMap = HashMap<(pigeon_usage::Provider, String), pigeon_usage::Totals>;
static SESSIONS: Mutex<Option<(Instant, std::sync::Arc<SessionMap>)>> = Mutex::new(None);

/// Usage totals per provider session, for cost per agent in the watch. `None`
/// while usage is off. Reads the same cached scan as the Usage page and
/// rescans only when it is older than a minute.
pub(crate) fn session_totals(home: &Path) -> Option<std::sync::Arc<SessionMap>> {
    let s = settings(home);
    if !s.enabled {
        return None;
    }
    let mut guard = SCAN.lock().ok()?;
    let scan = guard.get_or_insert_with(Scan::default);
    if scan.at.is_none_or(|t| t.elapsed() >= RESCAN) {
        rescan(&s, scan, now());
    }
    let at = scan.at?;
    if let Some((seen, map)) = SESSIONS.lock().ok()?.as_ref()
        && *seen == at
    {
        return Some(map.clone());
    }
    let mut records: Vec<Record> = scan
        .files
        .values()
        .flat_map(|f| f.records.iter().cloned())
        .chain(scan.dbs.values().flat_map(|d| d.records.iter().cloned()))
        .collect();
    drop(guard);
    pigeon_usage::dedupe(&mut records);
    let map = std::sync::Arc::new(pigeon_usage::by_session(&records));
    if let Ok(mut cache) = SESSIONS.lock() {
        *cache = Some((at, map.clone()));
    }
    Some(map)
}

/// Settings as views see them. The OTLP token appears only on the owner socket,
/// through `usage_otel`, so a browser view never holds it.
fn public(s: &Settings) -> Value {
    json!({"enabled":s.enabled,"claude":s.claude,"codex":s.codex,
        "antigravity":s.antigravity,"opencode":s.opencode,"limit_alert":s.limit_alert,
        "otel":s.otel,"otel_port":s.otel_port})
}

fn set(home: &Path, req: &Value) -> Out<Value> {
    let _lock = EDIT.lock().map_err(|_| "usage_unavailable")?;
    let mut s = settings(home);
    let flag = |key: &str| -> Out<Option<bool>> {
        match req.get(key) {
            None => Ok(None),
            Some(v) => v
                .as_bool()
                .map(Some)
                .ok_or_else(|| "invalid_request".into()),
        }
    };
    if let Some(v) = flag("enabled")? {
        s.enabled = v;
    }
    if let Some(v) = flag("claude")? {
        s.claude = v;
    }
    if let Some(v) = flag("codex")? {
        s.codex = v;
    }
    if let Some(v) = flag("antigravity")? {
        s.antigravity = v;
    }
    if let Some(v) = flag("opencode")? {
        s.opencode = v;
    }
    if let Some(v) = req.get("limit_alert") {
        s.limit_alert = v
            .as_u64()
            .filter(|n| (50..=100).contains(n))
            .ok_or("invalid_request")?;
    }
    let encoded = serde_json::to_vec(&s).map_err(|_| "usage_unavailable")?;
    write_private(&settings_path(home), &encoded)?;
    if !s.enabled {
        // Drop what was read so a later turn-on starts from the files again.
        if let Ok(mut guard) = SCAN.lock() {
            *guard = None;
        }
    } else if let Ok(mut guard) = SCAN.lock()
        && let Some(scan) = guard.as_mut()
    {
        scan.quotas = Default::default();
        scan.at = None;
    }
    Ok(public(&s))
}

/// Owner socket only: turns the receiver on or off and returns how to point
/// Claude Code at it.
fn otel_set(home: &Path, req: &Value) -> Out<Value> {
    let _lock = EDIT.lock().map_err(|_| "usage_unavailable")?;
    let mut s = settings(home);
    match req.get("enabled") {
        None => {}
        Some(v) => s.otel = v.as_bool().ok_or("invalid_request")?,
    }
    if let Some(v) = req.get("port") {
        s.otel_port = v
            .as_u64()
            .filter(|p| (1024..=65_535).contains(p))
            .ok_or("invalid_request")? as u16;
    }
    if s.otel && (s.otel_token.len() != 48 || req["new_token"] == true) {
        s.otel_token = token()?;
    }
    if s.otel {
        s.enabled = true;
    }
    let encoded = serde_json::to_vec(&s).map_err(|_| "usage_unavailable")?;
    write_private(&settings_path(home), &encoded)?;
    OTEL_GEN.fetch_add(1, Ordering::SeqCst);
    if s.otel {
        start_receiver(home.to_path_buf(), &s)?;
        Ok(json!({"enabled":true,"port":s.otel_port,"env":otel_env(&s)}))
    } else {
        Ok(json!({"enabled":false}))
    }
}

fn otel_env(s: &Settings) -> Value {
    json!({
        "CLAUDE_CODE_ENABLE_TELEMETRY":"1",
        "OTEL_METRICS_EXPORTER":"otlp",
        "OTEL_EXPORTER_OTLP_METRICS_PROTOCOL":"http/json",
        "OTEL_EXPORTER_OTLP_METRICS_ENDPOINT":format!("http://127.0.0.1:{}/v1/metrics", s.otel_port),
        "OTEL_EXPORTER_OTLP_METRICS_HEADERS":format!("Authorization=Bearer {}", s.otel_token),
    })
}

pub fn request(home: &Path, req: &Value) -> Out<Value> {
    match req["op"].as_str() {
        Some("usage") => report(home, req),
        Some("usage_set") => set(home, req),
        Some("usage_otel") => otel_set(home, req),
        _ => Err("unsupported".into()),
    }
}

/// Called once at daemon start.
pub fn start(home: PathBuf) {
    let s = settings(&home);
    if s.enabled && s.otel && s.otel_token.len() == 48 {
        let _ = start_receiver(home, &s);
    }
}

fn start_receiver(home: PathBuf, s: &Settings) -> Out<()> {
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, s.otel_port)))
        .map_err(|_| "otel_port_unavailable")?;
    listener
        .set_nonblocking(true)
        .map_err(|_| "otel_port_unavailable")?;
    let generation = OTEL_GEN.load(Ordering::SeqCst);
    let token = s.otel_token.clone();
    thread::Builder::new()
        .name("pigeon-otel".into())
        .spawn(move || {
            while OTEL_GEN.load(Ordering::SeqCst) == generation {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = receive(&home, stream, &token);
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(250));
                    }
                    Err(_) => thread::sleep(Duration::from_millis(250)),
                }
            }
        })
        .map_err(|_| "usage_unavailable")?;
    Ok(())
}

fn verified(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.as_bytes()
            .iter()
            .zip(b.as_bytes())
            .fold(0_u8, |n, (x, y)| n | (x ^ y))
            == 0
}

/// One OTLP/HTTP JSON export. Anything else gets a bare error status.
fn receive(home: &Path, mut stream: TcpStream, token: &str) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let status = match head_and_body(&mut stream, token) {
        Ok(body) => match otel::parse(&body) {
            Ok(points) => {
                let at = now();
                let mut guard = otel_store(home);
                let store = guard.get_or_insert_with(otel::Store::default);
                store.ingest(&points, at);
                store.prune(at);
                if let Ok(bytes) = serde_json::to_vec(&*store)
                    && bytes.len() as u64 <= MAX_OTEL_STATE
                {
                    let _ = write_private(&otel_path(home), &bytes);
                }
                "200 OK"
            }
            Err(_) => "400 Bad Request",
        },
        Err(status) => status,
    };
    let body: &[u8] = if status.starts_with("200") {
        b"{}"
    } else {
        b""
    };
    write!(
        stream,
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)
}

fn head_and_body(stream: &mut TcpStream, token: &str) -> Result<Vec<u8>, &'static str> {
    let mut reader = BufReader::new(stream.take(MAX_OTEL_BODY as u64 + 16 * 1024));
    let mut line = String::new();
    reader.read_line(&mut line).map_err(|_| "400 Bad Request")?;
    let mut parts = line.split_whitespace();
    if parts.next() != Some("POST") {
        return Err("405 Method Not Allowed");
    }
    if parts.next() != Some("/v1/metrics") {
        return Err("404 Not Found");
    }
    let mut length = None;
    let mut kind = None;
    let mut auth = None;
    for _ in 0..64 {
        line.clear();
        reader.read_line(&mut line).map_err(|_| "400 Bad Request")?;
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            break;
        }
        let Some((name, value)) = trimmed.split_once(':') else {
            return Err("400 Bad Request");
        };
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "content-length" => length = value.parse::<usize>().ok(),
            "content-type" => kind = Some(value.to_ascii_lowercase()),
            "authorization" => auth = value.strip_prefix("Bearer ").map(str::to_owned),
            "content-encoding" if !value.eq_ignore_ascii_case("identity") => {
                return Err("415 Unsupported Media Type");
            }
            "transfer-encoding" => return Err("411 Length Required"),
            _ => {}
        }
    }
    if !auth.as_deref().is_some_and(|a| verified(a, token)) {
        return Err("401 Unauthorized");
    }
    if !kind.is_some_and(|k| k.split(';').next() == Some("application/json")) {
        return Err("415 Unsupported Media Type");
    }
    let length = length.ok_or("411 Length Required")?;
    if length > MAX_OTEL_BODY {
        return Err("413 Payload Too Large");
    }
    let mut body = vec![0_u8; length];
    reader
        .read_exact(&mut body)
        .map_err(|_| "400 Bad Request")?;
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn off_until_turned_on_and_token_stays_private() {
        let dir = home();
        let off = request(dir.path(), &json!({"op":"usage"})).unwrap();
        assert_eq!(off["enabled"], false);
        let on = request(
            dir.path(),
            &json!({"op":"usage_set","enabled":true,"limit_alert":90}),
        )
        .unwrap();
        assert_eq!(on["limit_alert"], 90);
        assert!(request(dir.path(), &json!({"op":"usage_set","limit_alert":10})).is_err());
        let mode = fs::metadata(settings_path(dir.path())).unwrap().mode();
        assert_eq!(mode & 0o777, 0o600);
        let mut s = settings(dir.path());
        s.otel_token = "x".repeat(48);
        write_private(&settings_path(dir.path()), &serde_json::to_vec(&s).unwrap()).unwrap();
        assert!(!public(&s).to_string().contains("xxxx"));
        let report = request(dir.path(), &json!({"op":"usage","offset":19800,"days":7})).unwrap();
        assert_eq!(report["enabled"], true);
        assert!(!report.to_string().contains("xxxx"));
        assert!(request(dir.path(), &json!({"op":"usage","offset":999_999})).is_err());
    }

    #[test]
    fn reads_appended_lines_only_once() {
        let dir = home();
        let path = dir.path().join("a.jsonl");
        let line = br#"{"type":"assistant","timestamp":"2026-12-15T05:00:00Z","sessionId":"s","requestId":"r1","message":{"id":"m1","model":"claude-opus-5-5","usage":{"input_tokens":10,"output_tokens":5}}}"#;
        let mut f = fs::File::create(&path).unwrap();
        f.write_all(line).unwrap();
        f.write_all(b"\n").unwrap();
        f.write_all(&line[..20]).unwrap(); // half-written
        let mut scan = FileScan::default();
        let mut budget = u64::MAX;
        read_file(&path, false, &mut scan, &mut budget);
        assert_eq!(scan.records.len(), 1);
        read_file(&path, false, &mut scan, &mut budget);
        assert_eq!(scan.records.len(), 1);
        f.write_all(&line[20..]).unwrap();
        f.write_all(b"\n").unwrap();
        read_file(&path, false, &mut scan, &mut budget);
        assert_eq!(scan.records.len(), 2);
    }

    #[test]
    fn resumes_a_file_the_budget_cut_short() {
        let dir = home();
        let path = dir.path().join("a.jsonl");
        let line = br#"{"type":"assistant","timestamp":"2026-12-15T05:00:00Z","sessionId":"s","requestId":"r1","message":{"id":"m1","model":"claude-opus-5-5","usage":{"input_tokens":10,"output_tokens":5}}}"#;
        let second = String::from_utf8_lossy(line)
            .replace("m1", "m2")
            .replace("r1", "r2");
        fs::write(&path, [&line[..], b"\n", second.as_bytes(), b"\n"].concat()).unwrap();
        let mut scan = FileScan::default();
        let mut budget = line.len() as u64 + 1;
        read_file(&path, false, &mut scan, &mut budget);
        assert_eq!(scan.records.len(), 1);
        let mut budget = u64::MAX;
        read_file(&path, false, &mut scan, &mut budget);
        assert_eq!(scan.records.len(), 2);
    }

    #[test]
    fn receiver_needs_the_token() {
        let dir = home();
        let s = Settings {
            enabled: true,
            otel: true,
            otel_port: 0,
            otel_token: "t".repeat(48),
            ..Settings::default()
        };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let send = |auth: &str| {
            let mut c = TcpStream::connect(addr).unwrap();
            let body = br#"{"resourceMetrics":[{"scopeMetrics":[{"metrics":[{"name":"claude_code.cost.usage","sum":{"aggregationTemporality":1,"dataPoints":[{"asDouble":0.5,"timeUnixNano":"0","attributes":[{"key":"model","value":{"stringValue":"claude-opus-5-5"}}]}]}}]}]}]}"#;
            write!(
                c,
                "POST /v1/metrics HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nAuthorization: Bearer {auth}\r\nContent-Length: {}\r\n\r\n",
                body.len()
            )
            .unwrap();
            c.write_all(body).unwrap();
            let (stream, _) = listener.accept().unwrap();
            receive(dir.path(), stream, &s.otel_token).unwrap();
            let mut out = String::new();
            c.read_to_string(&mut out).unwrap();
            out
        };
        assert!(send("wrong").starts_with("HTTP/1.1 401"));
        assert!(send(&s.otel_token).starts_with("HTTP/1.1 200"));
        let saved = read_private(&otel_path(dir.path()), MAX_OTEL_STATE).unwrap();
        assert!(String::from_utf8_lossy(&saved).contains("claude_code.cost.usage"));
    }
}
