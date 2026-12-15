//! Owner-side teammate request state. Only verified room events may enter this queue.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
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
    /// Counts per UTC day for the usage view. No question or answer text.
    #[serde(default)]
    tally: BTreeMap<u64, Tally>,
}
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq)]
struct Tally {
    asked: u64,
    drafted: u64,
    sent: u64,
    automatic: u64,
    declined: u64,
    failed: u64,
    /// Seconds from receipt to a ready draft, summed over drafted asks.
    draft_secs: u64,
}
const TALLY_DAYS: u64 = 30;
fn count(s: &mut State, now: u64, apply: impl FnOnce(&mut Tally)) {
    let day = now / 86_400;
    apply(s.tally.entry(day).or_default());
    s.tally.retain(|d, _| d + TALLY_DAYS > day);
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
        if s.queue.contains_key(request_id) {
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
        count(s, now, |t| t.asked += 1);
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
            count(s, clock(), |t| t.declined += 1);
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
                    && e.auto_epoch == s.auto_epoch
                    && s.rooms
                        .get(&e.room)
                        .is_some_and(|b| b.trusted.contains(&e.asker));
                e.phase = Phase::Review;
                let (now, received) = (clock(), e.received);
                count(s, now, |t| {
                    t.drafted += 1;
                    t.draft_secs += now.saturating_sub(received);
                });
            }
            _ => {
                e.phase = Phase::Failed;
                count(s, clock(), |t| t.failed += 1);
            }
        }
        Ok(())
    })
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

/// Teammate ask counts for the usage view: the last 7 UTC days and totals.
fn stats(tally: &BTreeMap<u64, Tally>, now: u64) -> Value {
    let today = now / 86_400;
    let mut total = Tally::default();
    let days = (0..7)
        .rev()
        .map(|back| {
            let day = today.saturating_sub(back);
            let t = tally.get(&day).copied().unwrap_or_default();
            total.asked += t.asked;
            total.drafted += t.drafted;
            total.sent += t.sent;
            total.automatic += t.automatic;
            total.declined += t.declined;
            total.failed += t.failed;
            total.draft_secs += t.draft_secs;
            json!({"day":day * 86_400,"asked":t.asked,"sent":t.sent,"failed":t.failed})
        })
        .collect::<Vec<_>>();
    let finished = total.drafted + total.failed;
    let failure = (finished > 0).then(|| total.failed as f64 * 100.0 / finished as f64);
    json!({
        "days":days,
        "asked":total.asked,"drafted":total.drafted,"sent":total.sent,
        "automatic":total.automatic,"declined":total.declined,"failed":total.failed,
        "average_draft_secs":(total.drafted > 0).then(|| total.draft_secs / total.drafted),
        "failure_percent":failure,
        // Worth a look once a few asks have run and a quarter or more failed.
        "alert":finished >= 4 && failure.is_some_and(|f| f >= 25.0),
    })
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
            let auto = e.automatic;
            count(s, clock(), |t| {
                t.sent += 1;
                t.automatic += u64::from(auto);
            });
            Ok(true)
        })
    })
}

/// The owner's global pause. Unreadable state counts as paused.
pub(crate) fn paused(home: &Path) -> bool {
    transaction(home, |s| Ok(s.paused)).unwrap_or(true)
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
        "ask_stats" => Ok(stats(&s.tally, clock())),
        "ask_settings" => {
            let room = raw(req, "room")?;
            let binding = s.rooms.get(room);
            Ok(
                json!({"configured":binding.is_some(),"provider":binding.map(|b| &b.provider),
                    "project":binding.map(|b| &b.project),"trusted":binding.map(|b| b.trusted.as_slice()).unwrap_or_default(),
                    "paused":s.paused}),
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
                let n = cancelled.len() as u64;
                count(s, clock(), |t| t.declined += n);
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
            count(s, clock(), |t| t.declined += 1);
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
    if req["op"] == "ask_pause" {
        if let Some(ids) = result["cancelled"].as_array() {
            for id in ids {
                let _ = crate::provider::request(&json!({"op":"cancel","request_id":id}));
            }
        }
        return Ok(json!({"paused":result["paused"]}));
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
        let mut failed = 0;
        for entry in s.queue.values_mut() {
            if entry.phase == Phase::Running {
                entry.phase = Phase::Failed;
                failed += 1;
            }
        }
        if failed > 0 {
            count(s, clock(), |t| t.failed += failed);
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
                        if room["state"] != "open" {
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
                        for row in rows {
                            if row["kind"] != "human"
                                || row["mine"] != false
                                || row["target"].as_str() != Some(mine)
                                || !row["reply_to"].is_null()
                            {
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
        let stats = request(&home, &json!({"op":"ask_stats"})).unwrap();
        assert!(stats["sent"].as_u64().unwrap() >= 1);
        assert!(stats["drafted"].as_u64().unwrap() >= 1);
        assert_eq!(stats["days"].as_array().unwrap().len(), 7);
        assert!(!stats.to_string().contains("Forty"));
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
