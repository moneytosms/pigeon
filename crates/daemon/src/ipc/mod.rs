//! Owner-only newline-delimited JSON on a private Unix domain socket.
//! No peer frame is ever passed into this dispatcher.
mod client;
#[cfg(test)]
mod tests;
use client::{MAX_REQUEST, MAX_RESPONSE, frame, home_path, read_frame, socket_path, verified_home};
pub use client::{ensure, request, subscribe};
use pigeon_store::{OwnerNote, Store};
use serde_json::{Value, json};
use std::{
    fs::{self, DirBuilder, File, OpenOptions, Permissions},
    io::{BufReader, ErrorKind, Write},
    os::unix::{
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

type Out<T> = Result<T, String>;
pub(crate) fn web_socket() -> Out<PathBuf> {
    socket_path()
}
struct Server {
    home: PathBuf,
    db: Mutex<Store>,
    stop: AtomicBool,
    connections: AtomicUsize,
}

static NAME: Mutex<String> = Mutex::new(String::new());

/// Called only with local owner actions or vetted, independently approved
/// replies. Never accept a message kind from the client. A client reply-to is
/// only ever a human reply in a shared room; see `Server::dispatch`.
pub(crate) fn rooms(home: &Path, req: &Value) -> Out<Value> {
    let name = NAME.lock().map_err(|_| "unavailable")?;
    // Relay settings are device configuration, usable before choosing a name.
    let settings = matches!(req["op"].as_str(), Some("relays" | "relays_set"));
    if name.is_empty() && !settings {
        return if req["op"] == "rooms" {
            Ok(json!([]))
        } else {
            Err("name_required".into())
        };
    }
    let mut trusted = req.clone();
    if !name.is_empty() {
        trusted["local_name"] = json!(&*name);
    }
    pigeon_rooms::request(home, &trusted).map_err(|e| {
        // Channel refusals already carry a stable code such as not_owner.
        if !e.is_empty() && e.len() <= 32 && e.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        {
            return e;
        }
        match req["op"].as_str() {
            Some("join") if e == pigeon_rooms::INVITE_NEEDS_UPDATE => "invite_needs_update",
            _ if e == pigeon_rooms::DEVICE_KEY_ERROR => pigeon_rooms::DEVICE_KEY_ERROR,
            _ if e == pigeon_rooms::INVITE_EXPIRED => "invite_expired",
            _ if e == pigeon_rooms::INVALID_EXPIRY => "invalid_expiry",
            Some("join") => "invalid_invite",
            Some("send") => "send_refused",
            Some("relays_set") => "invalid_relay",
            _ => "room_unavailable",
        }
        .to_owned()
    })
}
fn storage(e: pigeon_store::Error) -> String {
    match e {
        pigeon_store::Error::Invalid => "invalid",
        _ => "storage",
    }
    .into()
}
fn local(note: OwnerNote) -> Value {
    json!({"id":note.id.to_string(),"room":"local","author":"local","name":note.name,
        "text":note.text,"at":note.at,"kind":"human","mine":true,"delivered":true})
}
fn op(req: &Value) -> Out<&str> {
    req["op"].as_str().ok_or_else(|| "invalid".into())
}
fn room(req: &Value) -> Out<&str> {
    match req.get("room") {
        None => Ok("local"),
        Some(Value::String(s)) if !s.is_empty() && s.len() <= 128 => Ok(s),
        _ => Err("invalid_room".into()),
    }
}
impl Server {
    fn store(&self) -> Out<std::sync::MutexGuard<'_, Store>> {
        self.db.lock().map_err(|_| "storage".into())
    }
    fn status(&self) -> Out<Value> {
        let mut status = json!({
            "pid":std::process::id(),
            "name":self.store()?.owner_name().map_err(storage)?,
            "app":pigeon_room_wire::APP_VERSION,
            "protocol":pigeon_room_wire::PROTOCOL,
            "network":pigeon_rooms::network(&self.home),
        });
        if let Some(update) = pigeon_rooms::update_hint(&self.home) {
            status["update"] = update;
        }
        // Present only when a newer release is published. See update.rs.
        if let Some(release) = crate::update::status() {
            status["release"] = release;
        }
        Ok(status)
    }
    /// Local search over owner notes and shared room history. Terms never
    /// leave this device.
    fn search(&self, req: &Value) -> Out<Value> {
        let query = req["query"].as_str().ok_or("invalid")?;
        let terms = pigeon_core::search::terms(query).ok_or("invalid")?;
        let limit = match req.get("limit") {
            None => 20,
            Some(n) => n
                .as_u64()
                .filter(|n| (1..=50).contains(n))
                .ok_or("invalid")?,
        };
        let only = req.get("room").map(|_| room(req)).transpose()?;
        let mut hits = Vec::new();
        if only.is_none_or(|r| r == "local") {
            for note in self
                .store()?
                .search_owner_notes(&terms, limit as usize)
                .map_err(storage)?
            {
                let mut v = local(note);
                v["room_name"] = json!("Local");
                hits.push(v);
            }
        }
        if only != Some("local") {
            let named = !NAME.lock().map_err(|_| "unavailable")?.is_empty();
            let mut forward = json!({"op":"search","query":query,"limit":limit});
            if let Some(r) = only {
                forward["room"] = json!(r);
            }
            match rooms(&self.home, &forward) {
                Ok(Value::Array(found)) => hits.extend(found),
                Ok(_) => return Err("room_unavailable".into()),
                // Without a name there are no shared rooms to search yet.
                Err(_) if !named && only.is_none() => {}
                Err(e) => return Err(e),
            }
        }
        hits.sort_by_key(|v| std::cmp::Reverse(v["at"].as_u64().unwrap_or(0)));
        hits.truncate(limit as usize);
        Ok(Value::Array(hits))
    }
    fn dispatch(&self, req: &Value) -> Out<Value> {
        if self.stop.load(Ordering::SeqCst) {
            return Err("stopping".into());
        }
        if ["kind", "author", "local_name", "mine", "delivered"]
            .iter()
            .any(|k| req.get(k).is_some())
        {
            return Err("invalid".into());
        }
        if let Some(parent) = req.get("reply_to") {
            // Only a person's reply in a shared room. The message kind stays
            // human; pigeon answers and receipts never come from a client.
            if op(req)? != "send"
                || room(req)? == "local"
                || !parent
                    .as_str()
                    .is_some_and(|id| pigeon_room_wire::valid_id(id, 32))
            {
                return Err("invalid".into());
            }
        }
        match op(req)? {
            "status" => self.status(),
            "stop" => {
                self.stop.store(true, Ordering::SeqCst);
                crate::provider::cancel_all();
                Ok(json!({"stopping":true}))
            }
            "profile" => {
                if let Some(value) = req.get("name") {
                    let name = value
                        .as_str()
                        .filter(|s| pigeon_room_wire::valid_name(s))
                        .ok_or("invalid")?;
                    let mut stored = NAME.lock().map_err(|_| "unavailable")?;
                    self.store()?.set_owner_name(name).map_err(storage)?;
                    *stored = name.to_owned();
                    drop(stored);
                    let _ = rooms(&self.home, &json!({"op":"rooms"}));
                }
                self.status()
            }
            "send" if room(req)? == "local" => {
                if req.get("kind").is_some()
                    || req.get("target").is_some()
                    || req.get("channel").is_some()
                {
                    return Err("invalid".into());
                }
                let text = req["text"].as_str().ok_or("invalid")?;
                let t = crate::now().map_err(|_| "clock")?;
                Ok(local(
                    self.store()?.save_owner_note(text, t).map_err(storage)?,
                ))
            }
            "tail" if room(req)? == "local" => {
                if req.get("channel").is_some() {
                    return Err("invalid".into());
                }
                let limit = match req.get("limit") {
                    None => 50,
                    Some(n) => n
                        .as_u64()
                        .filter(|n| (1..=100).contains(n))
                        .ok_or("invalid")?,
                };
                Ok(Value::Array(
                    self.store()?
                        .owner_notes(limit as usize, None)
                        .map_err(storage)?
                        .into_iter()
                        .map(local)
                        .collect(),
                ))
            }
            "notify_settings" => {
                let flag = |key: &str| match req.get(key) {
                    None => Ok(None),
                    Some(Value::Bool(b)) => Ok(Some(*b)),
                    Some(_) => Err("invalid".to_owned()),
                };
                let (enabled, preview, muted) =
                    (flag("enabled")?, flag("preview")?, flag("muted")?);
                let (agents, sound) = (flag("agents")?, flag("sound")?);
                let mut db = self.store()?;
                match (req.get("room"), muted) {
                    (None, None) => (),
                    (Some(Value::String(room)), Some(muted)) => {
                        db.set_muted(room, muted).map_err(storage)?
                    }
                    _ => return Err("invalid".into()),
                }
                db.set_notify(enabled, preview).map_err(storage)?;
                db.set_agent_alerts(agents, sound).map_err(storage)?;
                let saved = db.notify_settings().map_err(storage)?;
                Ok(
                    json!({"enabled":saved.enabled,"preview":saved.preview,"muted":saved.muted,
                    "agents":saved.agents,"sound":saved.sound}),
                )
            }
            "read" if room(req)? == "local" => {
                Ok(json!({"room":"local","unread":0,"mentions":0,"first_unread":null}))
            }
            "search" => self.search(req),
            "providers" | "ask" | "sessions" | "query" | "cancel" => crate::provider::request(req),
            "watch" | "watch_event" | "watch_label" | "watch_forget" | "watch_poll"
            | "watch_control" | "watch_peek" | "watch_focus" => {
                crate::watch::request(&self.home, req)
            }
            "board" | "board_refresh" | "board_add" | "board_remove" | "board_item"
            | "board_check" | "board_rename" | "board_metrics" | "board_guess" => {
                crate::board::request(&self.home, req)
            }
            "usage" | "usage_set" | "usage_otel" => crate::usage::request(&self.home, req),
            "agent_board" | "agent_board_set" | "agent_board_run" => {
                crate::agent_board::request(&self.home, req)
            }
            "team_share_view"
            | "team_share"
            | "team_summary"
            | "team_summary_review"
            | "team_board" => crate::team_board::request(&self.home, req),
            "project_save" | "project_remove" | "ask_inbox" | "ask_review" | "ask_binding"
            | "ask_trust" | "ask_pause" | "ask_log" | "ask_settings" | "ask_clear"
            | "ask_stats" | "ask_profile_set" | "autonomy_get" | "autonomy_set"
            | "autonomy_provider" | "presence" => crate::asks::owner_request(&self.home, req),
            // Mute is local pigeon state; only the channel list is read from the room.
            "channel_mute" | "channel_unmute" => {
                crate::asks::channel_mute(&self.home, req, |list| rooms(&self.home, list))
            }
            "channels" => crate::asks::with_mutes(&self.home, rooms(&self.home, req)?),
            "send" if req.get("reply_to").is_some() => {
                let sent = rooms(&self.home, req)?;
                // Answering a teammate's question yourself stops your pigeon.
                if let (Some(room), Some(parent)) =
                    (sent["room"].as_str(), sent["reply_to"].as_str())
                {
                    crate::asks::owner_answered(&self.home, room, &[parent]);
                }
                Ok(sent)
            }
            "invite" | "join" | "rooms" | "members" | "remove" | "approve" | "decline" | "send"
            | "tail" | "read" | "room_rename" | "room_extend" | "room_end" | "room_leave"
            | "channel_create" | "channel_rename" | "channel_archive" | "channel_move"
            | "channel_topic" | "pin" | "unpin" | "pins" | "relays" | "relays_set" => {
                rooms(&self.home, req)
            }
            _ => Err("unsupported".into()),
        }
    }
    fn stream(&self, s: &mut UnixStream, req: &Value) -> Out<()> {
        if room(req)? != "local" {
            return self.shared_stream(s, room(req)?);
        }
        let mut last = self
            .store()?
            .owner_notes(1, None)
            .map_err(storage)?
            .first()
            .map_or(0, |x| x.id);
        let mut status = Value::Null;
        let mut heartbeat = Instant::now();
        while !self.stop.load(Ordering::SeqCst) {
            let current = self.status()?;
            if status != current || heartbeat.elapsed() >= Duration::from_secs(10) {
                reply(
                    s,
                    Ok(
                        json!({"event":"status","state":"running","name":current["name"],"pid":current["pid"]}),
                    ),
                )?;
                status = current;
                heartbeat = Instant::now();
            }
            let notes = self
                .store()?
                .owner_notes(100, Some(last))
                .map_err(storage)?;
            for note in notes {
                last = note.id;
                reply(s, Ok(json!({"event":"message","message":local(note)})))?;
            }
            thread::sleep(Duration::from_millis(125));
        }
        reply(s, Ok(json!({"event":"status","state":"stopping"})))
    }
    fn shared_stream(&self, s: &mut UnixStream, id: &str) -> Out<()> {
        let req = json!({"op":"tail","room":id,"limit":200});
        let mut prior = Value::Null;
        let mut state = Value::Null;
        let mut heartbeat = Instant::now();
        while !self.stop.load(Ordering::SeqCst) {
            let membership = rooms(&self.home, &json!({"op":"members","room":id}))?;
            let summary = json!({"event":"status","room":id,"state":membership["state"],"direct":membership["direct"],"members":membership["members"],"pending":membership["pending"]});
            let current = rooms(&self.home, &req)?;
            let rows = current.as_array().ok_or("room_unavailable")?;
            if summary != state || heartbeat.elapsed() >= Duration::from_secs(10) {
                reply(s, Ok(summary.clone()))?;
                state = summary;
                heartbeat = Instant::now();
            }
            if let Some(previous) = prior.as_array() {
                let last = previous.last();
                let overlap = last.and_then(|end| rows.iter().position(|x| x["id"] == end["id"]));
                if last.is_some() && overlap.is_none() {
                    return Err("resync_required".into());
                }
                for row in rows.iter().skip(overlap.map_or(0, |i| i + 1)) {
                    reply(s, Ok(json!({"event":"message","message":row})))?;
                }
                for row in previous
                    .iter()
                    .filter(|x| x["mine"] == true && x["delivered"] == false)
                {
                    if let Some(now) = rows
                        .iter()
                        .find(|x| x["id"] == row["id"] && x["delivered"] == true)
                    {
                        reply(s, Ok(json!({"event":"delivery","message":now})))?;
                    }
                }
            }
            prior = current;
            thread::sleep(Duration::from_millis(300));
        }
        reply(s, Ok(json!({"event":"status","state":"stopping"})))
    }
    fn handle(&self, mut s: UnixStream) {
        #[cfg(target_os = "linux")]
        if rustix::net::sockopt::socket_peercred(&s).map(|peer| peer.uid)
            != Ok(rustix::process::geteuid())
        {
            return;
        }
        if s.set_read_timeout(Some(Duration::from_secs(5))).is_err()
            || s.set_write_timeout(Some(Duration::from_secs(5))).is_err()
        {
            return;
        }
        let result = match read_frame(&mut BufReader::new(&s), MAX_REQUEST) {
            Ok(req)
                if req["op"] == "web_start" && req.as_object().is_some_and(|v| v.len() == 1) =>
            {
                if let Err(e) = crate::web::owner(&mut s, &self.stop) {
                    let _ = reply(&mut s, Err(e));
                }
                return;
            }
            Ok(req) if req["op"] == "subscribe" => {
                if let Err(e) = self.stream(&mut s, &req) {
                    let _ = reply(&mut s, Err(e));
                }
                return;
            }
            Ok(req) => self.dispatch(&req),
            Err(e) => Err(e),
        };
        let _ = reply(&mut s, result);
    }
}
fn reply(s: &mut UnixStream, result: Out<Value>) -> Out<()> {
    let value = match result {
        Ok(data) => json!({"ok":true,"data":data}),
        Err(e) => {
            let code = if e.len() <= 64
                && !e.is_empty()
                && e.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
            {
                e.as_str()
            } else {
                "unavailable"
            };
            json!({"ok":false,"error":code})
        }
    };
    let bytes = frame(&value, MAX_RESPONSE)
        .unwrap_or_else(|_| b"{\"ok\":false,\"error\":\"too_large\"}\n".to_vec());
    s.write_all(&bytes).map_err(|_| "disconnected".into())
}
fn accepted(socket: UnixStream) -> Out<UnixStream> {
    socket.set_nonblocking(false).map_err(|_| "unavailable")?;
    Ok(socket)
}
fn bind(home: &Path) -> Out<UnixListener> {
    let socket = home.join("daemon.sock");
    match fs::symlink_metadata(&socket) {
        Ok(_) => {
            socket_path()?;
            fs::remove_file(&socket).map_err(|_| "invalid_socket")?;
        }
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        Err(_) => return Err("invalid_socket".into()),
    }
    let listener = UnixListener::bind(&socket).map_err(|_| "bind_failed")?;
    fs::set_permissions(&socket, Permissions::from_mode(0o600)).map_err(|_| "permissions")?;
    listener.set_nonblocking(true).map_err(|_| "unavailable")?;
    Ok(listener)
}

fn owner_lock(home: &Path) -> Out<Option<File>> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(home.join("daemon.lock"))
        .map_err(|_| "permissions")?;
    let meta = file.metadata().map_err(|_| "permissions")?;
    if !meta.is_file()
        || meta.nlink() != 1
        || meta.mode() & 0o077 != 0
        || meta.uid() != rustix::process::geteuid().as_raw()
    {
        return Err("permissions".into());
    }
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(_) => Err("lock_failed".into()),
    }
}
struct Connection(Arc<Server>);
impl Drop for Connection {
    fn drop(&mut self) {
        self.0.connections.fetch_sub(1, Ordering::SeqCst);
    }
}
struct Cleanup(PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
pub fn serve() -> Out<()> {
    match DirBuilder::new().mode(0o700).create(home_path()?) {
        Ok(()) => (),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
        Err(_) => return Err("private_home_required".into()),
    }
    let home = verified_home()?
        .canonicalize()
        .map_err(|_| "private_home_required")?;
    let Some(_lock) = owner_lock(&home)? else {
        return Ok(());
    };
    let db = Store::owner_store(&home).map_err(storage)?;
    *NAME.lock().map_err(|_| "unavailable")? = db.owner_name().map_err(storage)?;
    let state = Arc::new(Server {
        home: home.clone(),
        db: Mutex::new(db),
        stop: AtomicBool::new(false),
        connections: AtomicUsize::new(0),
    });
    let listener = bind(&home)?;
    let _cleanup = Cleanup(home.join("daemon.sock"));
    // A locked OS secret store keeps rooms closed but the daemon up. Each
    // later room request retries, so unlocking the store brings rooms back.
    match rooms(&home, &json!({"op":"rooms"})) {
        Err(e) if e == pigeon_rooms::DEVICE_KEY_ERROR => (),
        other => drop(other?),
    }
    crate::asks::start(home.clone());
    crate::usage::start(home.clone());
    crate::agent_board::start(home.clone());
    crate::team_board::start(home.clone());
    crate::watch::start(home.clone());
    crate::update::start(home.clone());
    while !state.stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((socket, _)) => {
                let Ok(socket) = accepted(socket) else {
                    continue;
                };
                if state.connections.load(Ordering::SeqCst) >= 64 {
                    drop(socket);
                    continue;
                }
                state.connections.fetch_add(1, Ordering::SeqCst);
                let connection = Connection(state.clone());
                let _ = thread::Builder::new().spawn(move || {
                    connection.0.handle(socket);
                    drop(connection);
                });
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(10)),
            Err(e) if e.kind() == ErrorKind::Interrupted => (),
            Err(_) => return Err("accept_failed".into()),
        }
    }
    drop(listener);
    let until = Instant::now() + Duration::from_secs(5);
    while state.connections.load(Ordering::SeqCst) != 0 && Instant::now() < until {
        thread::sleep(Duration::from_millis(20))
    }
    Ok(())
}
