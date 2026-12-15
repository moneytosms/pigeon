//! Owner-side teammate request state. Only verified room events may enter this queue.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Mutex,
};

const QUESTION_BYTES: usize = 1000;
const ANSWER_BYTES: usize = 4096;
const MAX_QUEUE: usize = 128;
const MAX_STATE: u64 = 2 * 1024 * 1024;
const EXPIRY: u64 = 15 * 60;
const MAX_QUEUED_PER_PROJECT: usize = 24;
const RATE_WINDOW: u64 = 60;
const PEER_RATE: usize = 4;
const GLOBAL_RATE: usize = 12;
const MAX_PAUSED_ROOMS: usize = 256;
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Binding {
    project: PathBuf,
    project_dev: u64,
    project_ino: u64,
    provider: String,
    epoch: u64,
    trusted: Vec<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Phase {
    Checking,
    Running,
    Review,
    Publishing,
    Sent,
    Declined,
    Failed,
    /// The owner replied in person. No draft is published and no receipt sent.
    Cancelled,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
struct Entry {
    room: String,
    asker: String,
    question: String,
    time: u64,
    received: u64,
    epoch: u64,
    phase: Phase,
    answer: Option<String>,
    automatic: bool,
    owner_prepared: bool,
    #[serde(default)]
    receipt_queued: bool,
    auto_epoch: u64,
}
#[derive(Default, Deserialize, Serialize)]
struct State {
    rooms: BTreeMap<String, Binding>,
    queue: BTreeMap<String, Entry>,
    paused: bool,
    auto_epoch: u64,
    /// Per-room kill switch. Independent of the binding so rebinding or
    /// clearing a room never silently resumes it.
    #[serde(default)]
    paused_rooms: BTreeSet<String>,
    /// When each room was last cleared. Requests sent at or before this time
    /// never re-enter the queue, so a clear cannot be undone by a rescan.
    #[serde(default)]
    cleared: BTreeMap<String, u64>,
}
impl State {
    fn room_paused(&self, room: &str) -> bool {
        self.paused_rooms.contains(room)
    }
}

pub struct Job {
    pub request_id: String,
    pub room: String,
    pub project: PathBuf,
    project_dev: u64,
    project_ino: u64,
    pub provider: String,
    pub question: String,
}
pub struct Reply<'a> {
    pub request_id: &'a str,
    pub room: &'a str,
    pub body: &'a str,
}

fn fail(c: &str) -> String {
    c.to_owned()
}
fn id(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn message_id(value: &str) -> bool {
    id(value, 32) || id(value, 64)
}
fn text(value: &str, max: usize) -> bool {
    !value.trim().is_empty()
        && value.len() <= max
        && !value
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
}
fn clock() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn fresh(start: u64, now: u64) -> bool {
    start <= now && now - start <= EXPIRY
}
fn raw<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| fail("invalid_request"))
}

fn transaction<T>(
    home: &Path,
    apply: impl FnOnce(&mut State) -> Result<T, String>,
) -> Result<T, String> {
    let _lock = LOCK.lock().map_err(|_| fail("asks_unavailable"))?;
    let location = home.join("teammate-requests.json");
    let mut state: State = match fs::symlink_metadata(&location) {
        Ok(info) => {
            if !info.is_file() || info.mode() & 0o077 != 0 || info.nlink() != 1 {
                return Err(fail("asks_unavailable"));
            }
            let file = OpenOptions::new()
                .read(true)
                .open(&location)
                .map_err(|_| fail("asks_unavailable"))?;
            let opened = file.metadata().map_err(|_| fail("asks_unavailable"))?;
            if opened.dev() != info.dev() || opened.ino() != info.ino() {
                return Err(fail("asks_unavailable"));
            }
            let mut bytes = Vec::new();
            file.take(MAX_STATE + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| fail("asks_unavailable"))?;
            if bytes.len() as u64 > MAX_STATE {
                return Err(fail("asks_unavailable"));
            }
            serde_json::from_slice(&bytes).map_err(|_| fail("asks_unavailable"))?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => State::default(),
        Err(_) => return Err(fail("asks_unavailable")),
    };
    let before = serde_json::to_vec(&state).map_err(|_| fail("asks_unavailable"))?;
    let result = apply(&mut state)?;
    let encoded = serde_json::to_vec(&state).map_err(|_| fail("asks_unavailable"))?;
    if encoded == before {
        return Ok(result);
    }
    if encoded.len() as u64 > MAX_STATE {
        return Err(fail("asks_unavailable"));
    }
    let mut random = [0_u8; 16];
    getrandom::fill(&mut random).map_err(|_| fail("asks_unavailable"))?;
    let nonce = random.map(|byte| format!("{byte:02x}")).join("");
    let staged = home.join(format!(".teammate-requests-{nonce}"));
    let persist = || -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&staged)?;
        file.write_all(&encoded)?;
        file.sync_all()?;
        fs::rename(&staged, &location)?;
        Ok(())
    };
    if persist().is_err() {
        let _ = fs::remove_file(staged);
        return Err(fail("asks_unavailable"));
    }
    Ok(result)
}

/// Called by the daemon, never by a request originating on a peer or over IPC.
/// `text_raw` must belong to a verified human message targeting this recipient.
pub fn enqueue_verified(
    home: &Path,
    request_id: &str,
    room: &str,
    asker: &str,
    text_raw: &str,
    at: u64,
) -> Result<bool, String> {
    let now = clock();
    if !message_id(request_id)
        || !id(room, 32)
        || !id(asker, 64)
        || !text(text_raw, QUESTION_BYTES)
        || looks_secret(text_raw)
        || !fresh(at, now)
        || text_raw.trim_start().starts_with(['>', '\x60'])
        || text_raw.contains("\x60\x60\x60")
    {
        return Ok(false);
    }
    transaction(home, |s| {
        let Some(binding) = s.rooms.get(room) else {
            return Ok(false);
        };
        if s.queue.contains_key(request_id) || s.cleared.get(room).is_some_and(|t| at <= *t) {
            return Ok(false);
        }
        // Keep one bounded window of terminal entries for dedupe and sent-log history.
        s.queue.retain(|_, e| {
            if e.phase == Phase::Sent {
                now.saturating_sub(e.time) <= 86_400
            } else if e.phase == Phase::Publishing {
                true // ambiguous delivery is never automatically retried
            } else {
                fresh(e.time, now)
            }
        });
        if s.queue.len() >= MAX_QUEUE {
            let oldest = s
                .queue
                .iter()
                .filter(|(_, e)| e.phase == Phase::Sent && !fresh(e.time, now))
                .min_by_key(|(_, e)| e.time)
                .map(|(k, _)| k.clone());
            if let Some(oldest) = oldest {
                s.queue.remove(&oldest);
            }
        }
        let recent = |e: &&Entry| now.saturating_sub(e.received) <= RATE_WINDOW;
        if s.queue.len() >= MAX_QUEUE
            || s.queue
                .values()
                .filter(|e| {
                    e.room == room
                        && matches!(e.phase, Phase::Checking | Phase::Running | Phase::Review)
                        && fresh(e.time, now)
                })
                .count()
                >= MAX_QUEUED_PER_PROJECT
            || s.queue.values().filter(recent).count() >= GLOBAL_RATE
            || s.queue
                .values()
                .filter(recent)
                .filter(|e| e.asker == asker)
                .count()
                >= PEER_RATE
        {
            return Ok(false);
        }
        s.queue.insert(
            request_id.to_owned(),
            Entry {
                room: room.to_owned(),
                asker: asker.to_owned(),
                question: text_raw.to_owned(),
                time: at,
                received: now,
                epoch: binding.epoch,
                phase: Phase::Checking,
                answer: None,
                automatic: false,
                owner_prepared: false,
                receipt_queued: false,
                auto_epoch: s.auto_epoch,
            },
        );
        Ok(true)
    })
}

/// Claims one draft job. No path, model, flags or tool grants come from `question`.
/// The caller must use only a provider that independently contains project access.
pub fn next(home: &Path, automatic_providers: &[&str]) -> Result<Option<Job>, String> {
    transaction(home, |s| {
        if s.queue
            .values()
            .any(|e| e.phase == Phase::Running && fresh(e.time, clock()))
        {
            return Ok(None);
        }
        let oldest = s
            .queue
            .iter_mut()
            .filter(|(_, e)| {
                e.phase == Phase::Checking
                    && fresh(e.time, clock())
                    && !s.paused_rooms.contains(&e.room)
                    && s.rooms.get(&e.room).is_some_and(|binding| {
                        binding.epoch == e.epoch
                            && (e.owner_prepared
                                || (!s.paused
                                    && e.auto_epoch == s.auto_epoch
                                    && binding.trusted.contains(&e.asker)
                                    && automatic_providers.contains(&binding.provider.as_str())))
                    })
            })
            .min_by_key(|(_, e)| e.time);
        let Some((request_id, e)) = oldest else {
            return Ok(None);
        };
        let Some(binding) = s.rooms.get(&e.room).filter(|b| b.epoch == e.epoch) else {
            e.phase = Phase::Declined;
            return Ok(None);
        };
        e.phase = Phase::Running;
        Ok(Some(Job {
            request_id: request_id.clone(),
            room: e.room.clone(),
            question: e.question.clone(),
            project: binding.project.clone(),
            project_dev: binding.project_dev,
            project_ino: binding.project_ino,
            provider: binding.provider.clone(),
        }))
    })
}

/// `contained` must only be true when the actual adapter proved project confinement.
pub fn finish(
    home: &Path,
    request_id: &str,
    answer: Result<&str, ()>,
    contained: bool,
) -> Result<(), String> {
    transaction(home, |s| {
        let e = s
            .queue
            .get_mut(request_id)
            .ok_or_else(|| fail("unknown_ask"))?;
        if e.phase != Phase::Running {
            return Err(fail("stale_ask"));
        }
        match answer {
            Ok(answer)
                if text(answer, ANSWER_BYTES)
                    && fresh(e.time, clock())
                    && s.rooms.get(&e.room).is_some_and(|b| b.epoch == e.epoch) =>
            {
                e.answer = Some(answer.to_owned());
                e.automatic = contained
                    && !looks_secret(answer)
                    && !s.paused
                    && !s.paused_rooms.contains(&e.room)
                    && e.auto_epoch == s.auto_epoch
                    && s.rooms
                        .get(&e.room)
                        .is_some_and(|b| b.trusted.contains(&e.asker));
                e.phase = Phase::Review;
            }
            _ => e.phase = Phase::Failed,
        }
        Ok(())
    })
}

/// The owner posted a human reply to these questions in `room`. Stop the
/// pigeon for each one unless publishing already began; a publish already in
/// flight is refused by room storage instead. Returns provider runs to cancel.
fn cancel_answered(home: &Path, room: &str, request_ids: &[&str]) -> Result<Vec<String>, String> {
    transaction(home, |s| {
        let mut running = Vec::new();
        for id in request_ids {
            let Some(e) = s.queue.get_mut(*id).filter(|e| e.room == room) else {
                continue;
            };
            if e.phase == Phase::Running {
                running.push((*id).to_owned());
            }
            if matches!(e.phase, Phase::Checking | Phase::Running | Phase::Review) {
                e.phase = Phase::Cancelled;
                e.answer = None;
                e.automatic = false;
            }
        }
        Ok(running)
    })
}

pub(crate) fn owner_answered(home: &Path, room: &str, request_ids: &[&str]) {
    for id in cancel_answered(home, room, request_ids).unwrap_or_default() {
        let _ = crate::provider::request(&json!({"op":"cancel","request_id":id}));
    }
}

fn looks_secret(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    [
        "-----begin ",
        "bearer ",
        "api_key",
        "api-key",
        "api key",
        "password",
        "secret",
        "access_token",
        "refresh_token",
        "sk-",
        "ghp_",
        "github_pat_",
        "xox",
        "akia",
        ".env",
    ]
    .iter()
    .any(|tag| lower.contains(tag))
}

fn expose(k: &str, e: &Entry) -> Value {
    json!({"id":k,"request_id":k,"room":e.room,"asker":e.asker,"question":e.question,
        "answer":e.answer,"at":e.time,"status":e.phase,"automatic":e.phase==Phase::Sent && e.automatic})
}

/// The callback performs a durable, idempotent send using request_id. If the
/// result is uncertain, the entry remains Publishing and is never retried.
pub fn publish(
    home: &Path,
    request_id: &str,
    automatic: bool,
    edit: Option<&str>,
    deliver: impl FnOnce(Reply<'_>) -> Result<(), String>,
) -> Result<bool, String> {
    transaction(home, |s| {
        let e = s
            .queue
            .get_mut(request_id)
            .ok_or_else(|| fail("unknown_ask"))?;
        if e.phase != Phase::Review || !fresh(e.time, clock()) {
            return Err(fail("stale_ask"));
        }
        let Some(b) = s.rooms.get(&e.room).filter(|b| b.epoch == e.epoch) else {
            return Err(fail("stale_ask"));
        };
        // A paused room never publishes, not even an owner-approved draft.
        if s.paused_rooms.contains(&e.room) {
            return if automatic {
                Ok(false)
            } else {
                Err(fail("room_paused"))
            };
        }
        if automatic
            && (edit.is_some()
                || s.paused
                || !e.automatic
                || e.auto_epoch != s.auto_epoch
                || !b.trusted.contains(&e.asker))
        {
            return Ok(false);
        }
        let body = edit
            .or(e.answer.as_deref())
            .filter(|body| text(body, ANSWER_BYTES))
            .ok_or_else(|| fail("invalid_answer"))?
            .to_owned();
        // Queue state and outbound effect must share deterministic correlation.
        e.answer = Some(body);
        e.automatic = automatic;
        e.phase = Phase::Publishing;
        Ok(true)
    })
    .and_then(|reserved| {
        if !reserved {
            return Ok(false);
        }
        transaction(home, |s| {
            let e = s
                .queue
                .get_mut(request_id)
                .ok_or_else(|| fail("unknown_ask"))?;
            if e.phase != Phase::Publishing
                || !fresh(e.time, clock())
                || s.paused_rooms.contains(&e.room)
                || !s.rooms.get(&e.room).is_some_and(|b| {
                    b.epoch == e.epoch
                        && (!automatic
                            || (!s.paused
                                && e.auto_epoch == s.auto_epoch
                                && b.trusted.contains(&e.asker)))
                })
            {
                return Err(fail("stale_ask"));
            }
            let body = e.answer.as_deref().ok_or_else(|| fail("invalid_answer"))?;
            deliver(Reply {
                request_id,
                room: &e.room,
                body,
            })?;
            e.phase = Phase::Sent;
            Ok(true)
        })
    })
}

pub fn request(home: &Path, req: &Value) -> Result<Value, String> {
    let op = raw(req, "op")?;
    transaction(home, |s| match op {
        "ask_inbox" | "ask_log" => {
            let room = req.get("room").and_then(Value::as_str);
            let mut out = s
                .queue
                .iter()
                .filter(|(_, e)| {
                    room.is_none_or(|r| r == e.room)
                        && if op == "ask_log" {
                            e.phase == Phase::Sent && e.automatic
                        } else {
                            e.phase != Phase::Sent
                        }
                })
                .collect::<Vec<_>>();
            out.sort_by_key(|(_, e)| std::cmp::Reverse(e.time));
            Ok(Value::Array(
                out.into_iter().map(|(k, e)| expose(k, e)).collect(),
            ))
        }
        "ask_settings" => {
            let room = raw(req, "room")?;
            let binding = s.rooms.get(room);
            Ok(
                json!({"configured":binding.is_some(),"provider":binding.map(|b| &b.provider),
                    "project":binding.map(|b| &b.project),"trusted":binding.map(|b| b.trusted.as_slice()).unwrap_or_default(),
                    "paused":s.paused,"room_paused":s.room_paused(room)}),
            )
        }
        "ask_binding" => {
            let room = raw(req, "room")?;
            let provider = raw(req, "provider")?;
            let project = PathBuf::from(raw(req, "project")?);
            if !id(room, 32)
                || !(matches!(provider, "codex" | "claude" | "opencode" | "agy")
                    || (provider == "fake"
                        && std::env::var("PIGEON_TEST_PROVIDER").ok().as_deref() == Some("1")))
                || !project.is_absolute()
                || !project.is_dir()
                || project.canonicalize().ok().as_ref() != Some(&project)
            {
                return Err(fail("invalid_binding"));
            }
            if s.rooms.len() >= 64 && !s.rooms.contains_key(room) {
                return Err(fail("too_many_bindings"));
            }
            let meta = fs::metadata(&project).map_err(|_| fail("invalid_binding"))?;
            let epoch = s.rooms.get(room).map_or(1, |b| b.epoch.saturating_add(1));
            s.rooms.insert(
                room.to_owned(),
                Binding {
                    project,
                    project_dev: meta.dev(),
                    project_ino: meta.ino(),
                    provider: provider.to_owned(),
                    epoch,
                    trusted: Vec::new(),
                },
            );
            Ok(json!({"configured":true}))
        }
        "ask_trust" => {
            let room = raw(req, "room")?;
            let member = raw(req, "member")?;
            let enable = req
                .get("enabled")
                .and_then(Value::as_bool)
                .ok_or_else(|| fail("invalid_request"))?;
            if !id(member, 64) {
                return Err(fail("invalid_member"));
            }
            let b = s.rooms.get_mut(room).ok_or_else(|| fail("unbound_room"))?;
            if b.trusted.iter().any(|v| v == member) != enable {
                s.auto_epoch = s.auto_epoch.saturating_add(1);
            }
            b.trusted.retain(|v| v != member);
            if enable {
                if b.trusted.len() >= 10 {
                    return Err(fail("too_many_members"));
                }
                b.trusted.push(member.to_owned());
            }
            Ok(json!({"enabled":enable}))
        }
        "ask_pause" if req.get("room").is_some() => {
            let room = raw(req, "room")?;
            let paused = req
                .get("paused")
                .and_then(Value::as_bool)
                .ok_or_else(|| fail("invalid_request"))?;
            if !id(room, 32) {
                return Err(fail("invalid_room"));
            }
            let mut cancelled = Vec::new();
            if paused {
                if !s.paused_rooms.contains(room) && s.paused_rooms.len() >= MAX_PAUSED_ROOMS {
                    return Err(fail("too_many_paused_rooms"));
                }
                s.paused_rooms.insert(room.to_owned());
                // A room kill switch stops owner-prepared work too.
                for (id, entry) in &mut s.queue {
                    if entry.room == room && entry.phase == Phase::Running {
                        entry.phase = Phase::Declined;
                        cancelled.push(id.clone());
                    }
                }
            } else {
                s.paused_rooms.remove(room);
            }
            Ok(json!({"room":room,"paused":paused,"cancelled":cancelled}))
        }
        "ask_clear" => {
            let room = raw(req, "room")?;
            if !id(room, 32) {
                return Err(fail("invalid_room"));
            }
            let now = clock();
            let cancelled = s
                .queue
                .iter()
                .filter(|(_, e)| e.room == room && e.phase == Phase::Running)
                .map(|(k, _)| k.clone())
                .collect::<Vec<_>>();
            let before = s.queue.len();
            s.queue.retain(|_, e| e.room != room);
            let removed = before - s.queue.len();
            s.rooms.remove(room);
            // Older entries are already rejected as stale by enqueue_verified.
            s.cleared.retain(|_, t| now.saturating_sub(*t) <= EXPIRY);
            s.cleared.insert(room.to_owned(), now);
            Ok(json!({"cleared":true,"removed":removed,"cancelled":cancelled}))
        }
        "ask_pause" => {
            let paused = req
                .get("paused")
                .and_then(Value::as_bool)
                .ok_or_else(|| fail("invalid_request"))?;
            let mut cancelled = Vec::new();
            if paused && !s.paused {
                s.auto_epoch = s.auto_epoch.saturating_add(1);
                for (id, entry) in &mut s.queue {
                    if entry.phase == Phase::Running && !entry.owner_prepared {
                        entry.phase = Phase::Declined;
                        cancelled.push(id.clone());
                    }
                }
            }
            s.paused = paused;
            Ok(json!({"paused":s.paused,"cancelled":cancelled}))
        }
        "ask_review" if raw(req, "decision")? == "prepare" => {
            let key = raw(req, "request_id")?;
            let e = s.queue.get_mut(key).ok_or_else(|| fail("unknown_ask"))?;
            if e.phase != Phase::Checking || !fresh(e.time, clock()) {
                return Err(fail("stale_ask"));
            }
            e.owner_prepared = true;
            Ok(json!({"prepared":true}))
        }
        "ask_review" if raw(req, "decision")? == "decline" => {
            let key = raw(req, "request_id")?;
            let e = s.queue.get_mut(key).ok_or_else(|| fail("unknown_ask"))?;
            if !matches!(e.phase, Phase::Checking | Phase::Running | Phase::Review) {
                return Err(fail("stale_ask"));
            }
            e.phase = Phase::Declined;
            e.answer = None;
            e.automatic = false;
            Ok(json!({"declined":true}))
        }
        _ => Err(fail("unsupported_ask_operation")),
    })
}

/// Owner socket actions go through this entry. The wire cannot call it.
pub(crate) fn owner_request(home: &Path, req: &Value) -> Result<Value, String> {
    if req["op"] == "ask_review" && req["decision"] == "approve" {
        let key = raw(req, "request_id")?;
        let edit = match req.get("text") {
            Some(Value::String(value)) => Some(value.as_str()),
            Some(_) => return Err(fail("invalid_answer")),
            None => None,
        };
        let sent = publish(home, key, false, edit, |reply| send_reply(home, reply))?;
        return Ok(json!({"sent":sent}));
    }
    let result = request(home, req)?;
    if req["op"] == "ask_pause" || req["op"] == "ask_clear" {
        if let Some(ids) = result["cancelled"].as_array() {
            for id in ids {
                let _ = crate::provider::request(&json!({"op":"cancel","request_id":id}));
            }
        }
        return Ok(if req["op"] == "ask_clear" {
            json!({"cleared":true,"removed":result["removed"]})
        } else if req.get("room").is_some() {
            json!({"room":result["room"],"paused":result["paused"]})
        } else {
            json!({"paused":result["paused"]})
        });
    }
    if req["op"] == "ask_review" && req["decision"] == "decline" {
        let _ = crate::provider::request(&json!({"op":"cancel","request_id":req["request_id"]}));
    }
    Ok(result)
}

fn send_reply(home: &Path, reply: Reply<'_>) -> Result<(), String> {
    crate::ipc::rooms(
        home,
        &json!({"op":"send","room":reply.room,"kind":"pigeon",
        "reply_to":reply.request_id,"text":reply.body}),
    )?;
    Ok(())
}

/// The only negative response to an asker is a signed closed-enum receipt.
/// Do not serialize a queue entry, project, prompt or provider error into chat.
/// Enqueue in the durable outbox before marking it here. The outbox deduplicates
/// by question across a crash in between. Skip expired and revoked requests.
fn flush_receipts(
    home: &Path,
    mut enqueue: impl FnMut(&Value) -> Result<(), String>,
) -> Result<(), String> {
    let pending = transaction(home, |s| {
        let mut pending = Vec::new();
        for (id, entry) in &s.queue {
            if entry.receipt_queued || !fresh(entry.time, clock()) {
                continue;
            }
            let status = match entry.phase {
                Phase::Declined => "declined",
                Phase::Failed => "failed",
                _ => continue,
            };
            pending.push(json!({"op":"send","room":entry.room,"reply_to":id,
                "kind":"ask_status","text":status}));
        }
        Ok(pending)
    })?;
    for req in pending {
        if enqueue(&req).is_ok() {
            transaction(home, |s| {
                if let Some(entry) = s.queue.get_mut(raw(&req, "reply_to")?) {
                    entry.receipt_queued = true;
                }
                Ok(())
            })?;
        }
    }
    Ok(())
}

/// Run room observation and provider work outside the IPC request threads.
pub(crate) fn start(home: PathBuf) {
    // Never automatically replay a provider invocation after a daemon restart.
    let _ = transaction(&home, |s| {
        for entry in s.queue.values_mut() {
            if entry.phase == Phase::Running {
                entry.phase = Phase::Failed;
            }
        }
        Ok(())
    });
    std::thread::spawn(move || {
        let mut automatic = Vec::new();
        let mut probed = None::<std::time::Instant>;
        loop {
            let rooms = transaction(&home, |s| Ok(s.rooms.keys().cloned().collect::<Vec<_>>()))
                .unwrap_or_default();
            if !rooms.is_empty() {
                let _ = flush_receipts(&home, |req| crate::ipc::rooms(&home, req).map(|_| ()));
                if probed.is_none_or(|last| last.elapsed() >= std::time::Duration::from_secs(20)) {
                    automatic = crate::provider::automatic_providers();
                    probed = Some(std::time::Instant::now());
                }
                if let Ok(summary) = crate::ipc::rooms(&home, &json!({"op":"rooms"}))
                    && let Some(roster) = summary.as_array()
                {
                    for room in roster {
                        let Some(key) = room["id"]
                            .as_str()
                            .filter(|id| rooms.iter().any(|r| r == id))
                        else {
                            continue;
                        };
                        let Some(mine) = room["mine"].as_str().filter(|id| !id.is_empty()) else {
                            continue;
                        };
                        // Asks still arrive directly from members while the host is away.
                        if room["state"] != "open" && room["direct"] != true {
                            continue;
                        }
                        let through = clock();
                        let Ok(rows) = crate::ipc::rooms(
                            &home,
                            &json!({"op":"targeted_asks","room":key,
                                "from":through.saturating_sub(EXPIRY),"through":through}),
                        ) else {
                            continue;
                        };
                        let Some(rows) = rows.as_array() else {
                            continue;
                        };
                        // Human replies never wake a pigeon, even when they
                        // also mention someone: only a root question does.
                        let mut answered = Vec::new();
                        for row in rows {
                            if row["kind"] != "human"
                                || row["mine"] != false
                                || row["target"].as_str() != Some(mine)
                                || !row["reply_to"].is_null()
                            {
                                continue;
                            }
                            if row["replied"] != false {
                                answered.extend(row["id"].as_str());
                                continue;
                            }
                            let fields = (
                                row["id"].as_str(),
                                row["author"].as_str(),
                                row["text"].as_str(),
                                row["at"].as_u64(),
                            );
                            if let (Some(id), Some(author), Some(body), Some(time)) = fields
                                && room["members"].as_array().is_some_and(|members| {
                                    members.iter().any(|m| m["id"].as_str() == Some(author))
                                })
                            {
                                let _ = enqueue_verified(&home, id, key, author, body, time);
                            }
                        }
                        if !answered.is_empty() {
                            owner_answered(&home, key, &answered);
                        }
                    }
                }
                if let Ok(Some(job)) = next(&home, &automatic) {
                    let ask_home = home.clone();
                    std::thread::spawn(move || {
                        let safe_auto = crate::provider::automatic_provider_ready(&job.provider);
                        let answer = crate::provider::request_if_authorized(
                            &json!({"op":"ask","request_id":job.request_id,
                                "provider":job.provider,"project":job.project,"question":job.question}),
                            || {
                                let same_project = job.project.canonicalize().ok().as_ref()
                                    == Some(&job.project)
                                    && fs::metadata(&job.project).is_ok_and(|m| {
                                        m.is_dir()
                                            && m.dev() == job.project_dev
                                            && m.ino() == job.project_ino
                                    });
                                // After the provider registers cancellation, check
                                // current consent and binding before invoking it.
                                same_project
                                    && transaction(&ask_home, |s| {
                                        Ok(s.queue.get(&job.request_id).is_some_and(|e| {
                                            e.phase == Phase::Running
                                                && e.room == job.room
                                                && !s.room_paused(&e.room)
                                                && s.rooms
                                                    .get(&e.room)
                                                    .is_some_and(|b| b.epoch == e.epoch)
                                                && (e.owner_prepared
                                                    || (safe_auto
                                                        && !s.paused
                                                        && s.auto_epoch == e.auto_epoch
                                                        && s.rooms.get(&e.room).is_some_and(|b| {
                                                            b.epoch == e.epoch
                                                                && b.trusted.contains(&e.asker)
                                                        })))
                                        }))
                                    })
                                    .unwrap_or(false)
                            },
                        )
                        .ok();
                        if finish(
                            &ask_home,
                            &job.request_id,
                            answer.as_ref().and_then(|a| a["answer"].as_str()).ok_or(()),
                            safe_auto,
                        )
                        .is_ok()
                        {
                            let _ = publish(&ask_home, &job.request_id, true, None, |reply| {
                                send_reply(&ask_home, reply)
                            });
                        }
                    });
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(900));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    const ROOM: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const PEER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const ID: &str = "cccccccccccccccccccccccccccccccc";

    fn bind(home: &Path, room: &str) {
        request(
            home,
            &json!({"op":"ask_binding","room":room,"provider":"codex","project":home}),
        )
        .unwrap();
    }
    fn trust(home: &Path) {
        request(
            home,
            &json!({"op":"ask_trust","room":ROOM,"member":PEER,"enabled":true}),
        )
        .unwrap();
    }
    fn queue(home: &Path, answer: &str, checked: bool) {
        assert!(enqueue_verified(home, ID, ROOM, PEER, "How many tests pass?", clock()).unwrap());
        assert!(!enqueue_verified(home, ID, ROOM, PEER, "How many tests pass?", clock()).unwrap());
        assert!(next(home, &[]).unwrap().is_none());
        request(
            home,
            &json!({"op":"ask_review","request_id":ID,"decision":"prepare"}),
        )
        .unwrap();
        let job = next(home, &[]).unwrap().unwrap();
        assert_eq!(job.request_id, ID);
        assert!(next(home, &[]).unwrap().is_none());
        finish(home, ID, Ok(answer), checked).unwrap();
    }

    #[test]
    fn untrusted_peers_require_owner_confirmation_and_cannot_replay() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        queue(&home, "Forty", true);
        assert!(!publish(&home, ID, true, None, |_| panic!()).unwrap());
        assert!(
            publish(&home, ID, false, Some("Forty-one"), |r| {
                assert_eq!((r.request_id, r.room, r.body), (ID, ROOM, "Forty-one"));
                Ok(())
            })
            .unwrap()
        );
        assert!(publish(&home, ID, false, None, |_| panic!()).is_err());
    }

    #[test]
    fn automatic_is_logged_and_pause_prevents_publishing() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        trust(&home);
        queue(&home, "Forty", true);
        request(&home, &json!({"op":"ask_pause","paused":true})).unwrap();
        assert!(!publish(&home, ID, true, None, |_| panic!()).unwrap());
        request(&home, &json!({"op":"ask_pause","paused":false})).unwrap();
        assert!(!publish(&home, ID, true, None, |_| panic!()).unwrap());
        let second = "dddddddddddddddddddddddddddddddd";
        assert!(enqueue_verified(&home, second, ROOM, PEER, "Are tests okay?", clock()).unwrap());
        assert_eq!(next(&home, &["codex"]).unwrap().unwrap().request_id, second);
        finish(&home, second, Ok("Forty"), true).unwrap();
        assert!(publish(&home, second, true, None, |_| Ok(())).unwrap());
        let log = request(&home, &json!({"op":"ask_log"})).unwrap();
        assert_eq!(log[0]["answer"], "Forty");
        assert_eq!(log[0]["status"], "sent");
    }

    #[test]
    fn secret_uncontained_and_changed_projects_require_review_or_drop() {
        for (answer, contained) in [("Bearer test-do-not-send", true), ("Forty", false)] {
            let temp = tempfile::tempdir().unwrap();
            let home = temp.path().canonicalize().unwrap();
            bind(&home, ROOM);
            trust(&home);
            queue(&home, answer, contained);
            assert!(!publish(&home, ID, true, None, |_| panic!()).unwrap());
            bind(&home, ROOM);
            assert!(publish(&home, ID, false, None, |_| panic!()).is_err());
        }
    }

    #[test]
    fn quoted_stale_and_over_rate_requests_never_enter_queue() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        assert!(!enqueue_verified(&home, ID, ROOM, PEER, "> quote @person", clock()).unwrap());
        assert!(
            !enqueue_verified(&home, ID, ROOM, PEER, "Question?", clock() - EXPIRY - 1).unwrap()
        );
        for n in 0..PEER_RATE {
            assert!(
                enqueue_verified(
                    &home,
                    &format!("{n:032x}"),
                    ROOM,
                    PEER,
                    "Questions?",
                    clock()
                )
                .unwrap()
            );
        }
        assert!(!enqueue_verified(&home, ID, ROOM, PEER, "One more?", clock()).unwrap());
    }

    #[test]
    fn ask_13_receipts_retry_without_disclosing_drafts_or_error_details() {
        for status in ["declined", "failed"] {
            let temp = tempfile::tempdir().unwrap();
            let home = temp.path().canonicalize().unwrap();
            bind(&home, ROOM);
            if status == "declined" {
                queue(&home, "Draft with confidential content", false);
                flush_receipts(&home, |_| panic!("review is not terminal")).unwrap();
                request(
                    &home,
                    &json!({"op":"ask_review","request_id":ID,"decision":"decline"}),
                )
                .unwrap();
            } else {
                assert!(enqueue_verified(&home, ID, ROOM, PEER, "Which test?", clock()).unwrap());
                request(
                    &home,
                    &json!({"op":"ask_review","request_id":ID,"decision":"prepare"}),
                )
                .unwrap();
                assert!(next(&home, &[]).unwrap().is_some());
                finish(&home, ID, Err(()), false).unwrap();
            }
            let mut calls = 0;
            for attempt in 1..=3 {
                flush_receipts(&home, |req| {
                    calls += 1;
                    assert_eq!(
                        *req,
                        json!({"op":"send","room":ROOM,"reply_to":ID,
                        "kind":"ask_status","text":status})
                    );
                    if attempt == 1 {
                        Err("offline".into())
                    } else {
                        Ok(())
                    }
                })
                .unwrap();
            }
            assert_eq!(calls, 2);
        }
    }

    const OTHER: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
    const PEER2: &str = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";

    fn trust_in(home: &Path, room: &str, member: &str) {
        request(
            home,
            &json!({"op":"ask_trust","room":room,"member":member,"enabled":true}),
        )
        .unwrap();
    }
    fn room_pause(home: &Path, room: &str, paused: bool) -> Value {
        owner_request(home, &json!({"op":"ask_pause","room":room,"paused":paused})).unwrap()
    }
    /// A provider job that the owner action cancels while it is running.
    /// The authorization closure answers true, so only the cancel flag stops it.
    fn cancelled_mid_run(home: &Path, request_id: &str, action: Value) -> String {
        crate::provider::request_if_authorized(
            &json!({"op":"ask","request_id":request_id,"provider":"codex",
                "project":home,"question":"Which test?"}),
            || {
                owner_request(home, &action).unwrap();
                true
            },
        )
        .unwrap_err()
    }

    #[test]
    fn room_pause_blocks_only_that_room() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        bind(&home, OTHER);
        trust_in(&home, ROOM, PEER);
        trust_in(&home, OTHER, PEER2);
        assert_eq!(
            room_pause(&home, ROOM, true),
            json!({"room":ROOM,"paused":true})
        );
        let settings = request(&home, &json!({"op":"ask_settings","room":ROOM})).unwrap();
        assert_eq!(
            (settings["paused"].clone(), settings["room_paused"].clone()),
            (json!(false), json!(true))
        );
        let other = request(&home, &json!({"op":"ask_settings","room":OTHER})).unwrap();
        assert_eq!(other["room_paused"], false);

        // Queued items in the paused room stay queued; owner preparation does not run them.
        assert!(enqueue_verified(&home, ID, ROOM, PEER, "Paused room?", clock()).unwrap());
        request(
            &home,
            &json!({"op":"ask_review","request_id":ID,"decision":"prepare"}),
        )
        .unwrap();
        let second = "dddddddddddddddddddddddddddddddd";
        assert!(enqueue_verified(&home, second, OTHER, PEER2, "Other room?", clock()).unwrap());
        assert_eq!(next(&home, &["codex"]).unwrap().unwrap().request_id, second);
        finish(&home, second, Ok("Forty"), true).unwrap();
        assert!(publish(&home, second, true, None, |_| Ok(())).unwrap());
        assert!(next(&home, &["codex"]).unwrap().is_none());
        let inbox = request(&home, &json!({"op":"ask_inbox","room":ROOM})).unwrap();
        assert_eq!(inbox[0]["status"], "checking");

        // Resume: the queued item runs, but a draft cannot publish while paused again.
        room_pause(&home, ROOM, false);
        assert_eq!(next(&home, &["codex"]).unwrap().unwrap().request_id, ID);
        finish(&home, ID, Ok("Forty"), true).unwrap();
        room_pause(&home, ROOM, true);
        assert!(!publish(&home, ID, true, None, |_| panic!()).unwrap());
        assert_eq!(
            publish(&home, ID, false, None, |_| panic!()).unwrap_err(),
            "room_paused"
        );
        room_pause(&home, ROOM, false);
        assert!(publish(&home, ID, false, None, |_| Ok(())).unwrap());
    }

    #[test]
    fn room_pause_cancels_running_work_in_that_room() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        trust_in(&home, ROOM, PEER);
        let run = "11111111111111111111111111111111";
        assert!(enqueue_verified(&home, run, ROOM, PEER, "Running?", clock()).unwrap());
        assert_eq!(next(&home, &["codex"]).unwrap().unwrap().request_id, run);
        let error = cancelled_mid_run(
            &home,
            run,
            json!({"op":"ask_pause","room":ROOM,"paused":true}),
        );
        assert_eq!(error, "cancelled");
        assert!(finish(&home, run, Ok("Forty"), true).is_err());
        let inbox = request(&home, &json!({"op":"ask_inbox","room":ROOM})).unwrap();
        assert_eq!(inbox[0]["status"], "declined");
    }

    #[test]
    fn global_pause_wins_over_an_unpaused_room() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        trust_in(&home, ROOM, PEER);
        room_pause(&home, ROOM, false);
        owner_request(&home, &json!({"op":"ask_pause","paused":true})).unwrap();
        let settings = request(&home, &json!({"op":"ask_settings","room":ROOM})).unwrap();
        assert_eq!(
            (settings["paused"].clone(), settings["room_paused"].clone()),
            (json!(true), json!(false))
        );
        assert!(enqueue_verified(&home, ID, ROOM, PEER, "Global pause?", clock()).unwrap());
        assert!(next(&home, &["codex"]).unwrap().is_none());
        // Room pause does not lift global pause, and lifting room pause does not either.
        room_pause(&home, ROOM, true);
        room_pause(&home, ROOM, false);
        assert!(next(&home, &["codex"]).unwrap().is_none());
    }

    #[test]
    fn clear_cancels_running_work_and_leaves_other_rooms_untouched() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        bind(&home, OTHER);
        trust_in(&home, ROOM, PEER);
        trust_in(&home, OTHER, PEER2);
        // A sent log entry and a running request in the cleared room.
        queue(&home, "Forty", true);
        assert!(publish(&home, ID, true, None, |_| Ok(())).unwrap());
        let run = "22222222222222222222222222222222";
        assert!(enqueue_verified(&home, run, ROOM, PEER, "Still running?", clock()).unwrap());
        assert_eq!(next(&home, &["codex"]).unwrap().unwrap().request_id, run);
        // Another room keeps its binding, trust and queue.
        let kept = "33333333333333333333333333333333";
        assert!(enqueue_verified(&home, kept, OTHER, PEER2, "Other room?", clock()).unwrap());

        let error = cancelled_mid_run(&home, run, json!({"op":"ask_clear","room":ROOM}));
        assert_eq!(error, "cancelled");
        assert!(finish(&home, run, Ok("Forty"), true).is_err());
        assert!(publish(&home, run, false, None, |_| panic!()).is_err());

        let settings = request(&home, &json!({"op":"ask_settings","room":ROOM})).unwrap();
        assert_eq!(settings["configured"], false);
        assert_eq!(settings["trusted"], json!([]));
        assert_eq!(
            request(&home, &json!({"op":"ask_inbox","room":ROOM})).unwrap(),
            json!([])
        );
        assert_eq!(
            request(&home, &json!({"op":"ask_log","room":ROOM})).unwrap(),
            json!([])
        );
        let other = request(&home, &json!({"op":"ask_settings","room":OTHER})).unwrap();
        assert_eq!(
            (other["configured"].clone(), other["trusted"].clone()),
            (json!(true), json!([PEER2]))
        );
        let inbox = request(&home, &json!({"op":"ask_inbox"})).unwrap();
        assert_eq!(inbox.as_array().unwrap().len(), 1);
        assert_eq!(inbox[0]["request_id"], kept);

        // A rescan after rebinding cannot bring cleared requests back.
        bind(&home, ROOM);
        assert!(!enqueue_verified(&home, run, ROOM, PEER, "Still running?", clock() - 1).unwrap());
        assert_eq!(
            owner_request(&home, &json!({"op":"ask_clear","room":ROOM})).unwrap(),
            json!({"cleared":true,"removed":0})
        );
    }

    #[test]
    fn room_operations_reject_invalid_rooms_and_read_old_state() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        for req in [
            json!({"op":"ask_pause","room":"../x","paused":true}),
            json!({"op":"ask_clear","room":"ABC"}),
        ] {
            assert_eq!(request(&home, &req).unwrap_err(), "invalid_room");
        }
        assert!(request(&home, &json!({"op":"ask_clear"})).is_err());
        assert!(request(&home, &json!({"op":"ask_pause","room":ROOM})).is_err());
        assert!(request(&home, &json!({"op":"ask_pause","room":7,"paused":true})).is_err());

        // A state file from before per-room pause still loads, and stays globally paused.
        let old = json!({"rooms":{},"queue":{},"paused":true,"auto_epoch":3});
        let location = home.join("teammate-requests.json");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&location)
            .unwrap();
        file.write_all(old.to_string().as_bytes()).unwrap();
        drop(file);
        let settings = request(&home, &json!({"op":"ask_settings","room":ROOM})).unwrap();
        assert_eq!(
            (settings["paused"].clone(), settings["room_paused"].clone()),
            (json!(true), json!(false))
        );
        room_pause(&home, ROOM, true);
        assert_eq!(
            request(&home, &json!({"op":"ask_settings","room":ROOM})).unwrap()["room_paused"],
            true
        );
    }

    #[test]
    fn owner_reply_cancels_queued_running_and_drafted_requests() {
        const OTHER: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
        for stage in ["queued", "running", "review"] {
            let temp = tempfile::tempdir().unwrap();
            let home = temp.path().canonicalize().unwrap();
            bind(&home, ROOM);
            assert!(enqueue_verified(&home, ID, ROOM, PEER, "Which branch?", clock()).unwrap());
            let prepare = json!({"op":"ask_review","request_id":ID,"decision":"prepare"});
            if stage != "queued" {
                request(&home, &prepare).unwrap();
                assert!(next(&home, &[]).unwrap().is_some());
            }
            if stage == "review" {
                finish(&home, ID, Ok("Draft answer"), true).unwrap();
            }
            // Same ID in another room is not this question.
            assert!(cancel_answered(&home, OTHER, &[ID]).unwrap().is_empty());
            let running = cancel_answered(&home, ROOM, &[ID]).unwrap();
            assert_eq!(running.len(), usize::from(stage == "running"));
            let inbox = request(&home, &json!({"op":"ask_inbox"})).unwrap();
            assert_eq!(inbox[0]["status"], "cancelled");
            assert!(inbox[0]["answer"].is_null());
            // Nothing resumes, publishes or tells the asker it was declined.
            assert!(next(&home, &[]).unwrap().is_none());
            assert!(finish(&home, ID, Ok("Late answer"), true).is_err());
            assert!(publish(&home, ID, false, None, |_| panic!()).is_err());
            assert!(publish(&home, ID, true, None, |_| panic!()).is_err());
            assert!(request(&home, &prepare).is_err());
            flush_receipts(&home, |_| panic!("no receipt after an owner reply")).unwrap();
            assert!(!enqueue_verified(&home, ID, ROOM, PEER, "Which branch?", clock()).unwrap());
        }
    }

    #[test]
    fn owner_reply_leaves_sent_and_publishing_requests_alone() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        queue(&home, "Forty", true);
        assert!(publish(&home, ID, false, None, |_| Err(fail("transport_error"))).is_err());
        assert!(cancel_answered(&home, ROOM, &[ID]).unwrap().is_empty());
        assert_eq!(
            request(&home, &json!({"op":"ask_inbox"})).unwrap()[0]["status"],
            "publishing"
        );
    }

    #[test]
    fn ambiguous_delivery_is_never_replayed() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        queue(&home, "Forty", true);
        assert!(publish(&home, ID, false, None, |_| Err(fail("transport_error"))).is_err());
        assert!(publish(&home, ID, false, None, |_| panic!()).is_err());
    }
}
