//! Owner-side teammate request state. Only verified room events may enter this queue.
pub(crate) mod projects;
use crate::autonomy::{self, Effect, Hold, Level, Rule};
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
const MAX_MUTED_CHANNELS: usize = 256;
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Binding {
    #[serde(default)]
    projects: Vec<String>,
    project: PathBuf,
    project_dev: u64,
    project_ino: u64,
    provider: String,
    #[serde(default)]
    profile: RoomProfile,
    epoch: u64,
    trusted: Vec<String>,
    #[serde(default)]
    level: Level,
    #[serde(default)]
    rules: Vec<Rule>,
    /// Automatic drafts held in a row. Reset by a send or a settings change.
    #[serde(default)]
    holds: u8,
    /// Auto mode stepped down to draft after repeated holds.
    #[serde(default)]
    stepped_down: bool,
}
use crate::provider::RoomProfile;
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
    /// The pigeon asked for the owner to look first. Never sent automatically.
    #[serde(default)]
    needs_owner: bool,
    /// Why autonomy left this for the owner. Local only.
    #[serde(default)]
    held: Option<String>,
    #[serde(default)]
    dnd_held: bool,
    #[serde(default)]
    dnd_cancelled: bool,
    /// Channel the question was asked in. Absent means `#general`, whose ID
    /// is the room ID (and for entries queued before channels existed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    channel: Option<String>,
}
impl Entry {
    fn channel(&self) -> &str {
        self.channel.as_deref().unwrap_or(&self.room)
    }
}
#[derive(Default, Deserialize, Serialize)]
struct State {
    #[serde(default)]
    projects: projects::Library,
    #[serde(default)]
    memory: crate::memory::Memory,
    rooms: BTreeMap<String, Binding>,
    queue: BTreeMap<String, Entry>,
    paused: bool,
    #[serde(default)]
    presence_mode: String,
    #[serde(default)]
    presence_status: String,
    auto_epoch: u64,
    /// Per-room kill switch. Independent of the binding so rebinding or
    /// clearing a room never silently resumes it.
    #[serde(default)]
    paused_rooms: BTreeSet<String>,
    /// When each room was last cleared. Requests sent at or before this time
    /// never re-enter the queue, so a clear cannot be undone by a rescan.
    #[serde(default)]
    cleared: BTreeMap<String, u64>,
    /// Per-channel mute, by room and then channel ID. Local only: it never
    /// reaches the room, and rebinding a room keeps it.
    #[serde(default)]
    muted_channels: Mutes,
    /// When each channel was last unmuted. Mentions sent at or before this
    /// time never enter the queue, so unmuting never wakes on them.
    #[serde(default)]
    unmuted_channels: BTreeMap<String, BTreeMap<String, u64>>,
    /// Counts per UTC day for the usage view. No question or answer text.
    #[serde(default)]
    tally: BTreeMap<u64, Tally>,
    /// Owner-cleared providers and the version each was cleared at.
    #[serde(default)]
    providers_cleared: crate::provider::Cleared,
    /// When automatic replies were sent, for the hourly cap.
    #[serde(default)]
    auto_sent: Vec<u64>,
}
impl State {
    fn room_paused(&self, room: &str) -> bool {
        self.paused_rooms.contains(room)
    }
}

type Mutes = BTreeMap<String, BTreeSet<String>>;
fn channel_muted(mutes: &Mutes, room: &str, channel: &str) -> bool {
    mutes.get(room).is_some_and(|set| set.contains(channel))
}
fn entry_muted(mutes: &Mutes, e: &Entry) -> bool {
    channel_muted(mutes, &e.room, e.channel())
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
    sources: Vec<projects::Source>,
    pub request_id: String,
    pub room: String,
    pub project: PathBuf,
    project_dev: u64,
    project_ino: u64,
    pub provider: String,
    pub question: String,
    pub memory: Value,
    pub profile: Value,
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
fn entry_fresh(e: &Entry, now: u64) -> bool {
    fresh(e.time, now) || e.dnd_held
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
/// The question is treated as asked in `#general`; the daemon itself uses
/// `enqueue_verified_in` with the message's channel.
#[cfg(test)]
pub fn enqueue_verified(
    home: &Path,
    request_id: &str,
    room: &str,
    asker: &str,
    text_raw: &str,
    at: u64,
) -> Result<bool, String> {
    enqueue_verified_in(home, request_id, room, room, asker, text_raw, at)
}

/// Like `enqueue_verified`, for a question asked in `channel` (an ID from the
/// verified message; `#general`'s ID is the room ID). A muted channel never
/// creates a request: the mention stays an ordinary chat message.
pub fn enqueue_verified_in(
    home: &Path,
    request_id: &str,
    room: &str,
    channel: &str,
    asker: &str,
    text_raw: &str,
    at: u64,
) -> Result<bool, String> {
    let now = clock();
    if !message_id(request_id)
        || !id(room, 32)
        || !id(channel, 32)
        || !id(asker, 64)
        || !text(text_raw, QUESTION_BYTES)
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
        if channel_muted(&s.muted_channels, room, channel)
            || s.unmuted_channels
                .get(room)
                .and_then(|m| m.get(channel))
                .is_some_and(|t| at <= *t)
        {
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
                    || (e.dnd_held
                        && matches!(e.phase, Phase::Checking | Phase::Running | Phase::Review))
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
                        && entry_fresh(e, now)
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
                channel: (channel != room).then(|| channel.to_owned()),
                needs_owner: false,
                held: None,
                dnd_held: s.presence_mode == "dnd",
                dnd_cancelled: false,
            },
        );
        s.memory.mention(request_id, room, channel, text_raw);
        count(s, now, |t| t.asked += 1);
        Ok(true)
    })
}

/// Claims one draft job. No path, model, flags or tool grants come from `question`.
/// The caller must use only a provider that independently contains project access.
pub fn next(home: &Path, automatic_providers: &[&str]) -> Result<Option<Job>, String> {
    transaction(home, |s| {
        if s.presence_mode == "dnd" {
            return Ok(None);
        }
        if s.queue
            .values()
            .any(|e| e.phase == Phase::Running && entry_fresh(e, clock()))
        {
            return Ok(None);
        }
        // Say locally why an ask waits, so the inbox isn't a mystery.
        let mut reasons = Vec::new();
        for (key, e) in &s.queue {
            if e.phase == Phase::Checking
                && !e.owner_prepared
                && e.held.is_none()
                && let Err(Some(hold)) = may_auto_run(s, e, automatic_providers)
            {
                reasons.push((key.clone(), hold.reason().to_owned()));
            }
        }
        for (key, reason) in reasons {
            if let Some(e) = s.queue.get_mut(&key) {
                e.held = Some(reason);
            }
        }
        let ready: Vec<String> = s
            .queue
            .iter()
            .filter(|(_, e)| {
                e.phase == Phase::Checking
                    && entry_fresh(e, clock())
                    && !s.paused_rooms.contains(&e.room)
                    && !entry_muted(&s.muted_channels, e)
                    && s.rooms.get(&e.room).is_some_and(|b| b.epoch == e.epoch)
                    && (e.owner_prepared || may_auto_run(s, e, automatic_providers).is_ok())
            })
            .map(|(k, _)| k.clone())
            .collect();
        let oldest = s
            .queue
            .iter_mut()
            .filter(|(k, _)| ready.contains(k))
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
            sources: if binding.projects.is_empty() {
                vec![]
            } else {
                projects::resolve(&s.projects, &binding.projects)?
            },
            request_id: request_id.clone(),
            room: e.room.clone(),
            question: e.question.clone(),
            memory: s.memory.context(&e.room, e.channel(), request_id),
            profile: json!(binding.profile),
            project: binding.project.clone(),
            project_dev: binding.project_dev,
            project_ino: binding.project_ino,
            provider: binding.provider.clone(),
        }))
    })
}

/// Whether a queued ask may run with nobody watching. `Err(None)` means
/// autonomy is off here; `Err(Some(_))` names the check that held it.
fn may_auto_run(s: &State, e: &Entry, automatic: &[&str]) -> Result<(), Option<Hold>> {
    let b = s
        .rooms
        .get(&e.room)
        .filter(|b| b.epoch == e.epoch)
        .ok_or(None)?;
    if s.paused
        || s.presence_mode == "dnd"
        || s.room_paused(&e.room)
        || entry_muted(&s.muted_channels, e)
        || e.auto_epoch != s.auto_epoch
        || b.level == Level::Ask
        || !automatic.contains(&b.provider.as_str())
    {
        return Err(None);
    }
    if autonomy::decide(&b.rules, &b.trusted, &e.asker, &e.question) != Effect::Allow {
        return Err(Some(Hold::Rule));
    }
    if looks_secret(&e.question) {
        return Err(Some(Hold::Secret));
    }
    autonomy::question_hold(&e.question).map_or(Ok(()), |h| Err(Some(h)))
}

fn sent_last_hour(s: &State, now: u64) -> usize {
    s.auto_sent
        .iter()
        .filter(|t| now.saturating_sub(**t) < 3600)
        .count()
}

/// Turn off everything automatic in flight: settings changed or were paused.
fn stop_automatic(s: &mut State) -> Vec<String> {
    s.auto_epoch = s.auto_epoch.saturating_add(1);
    let mut cancelled = Vec::new();
    for (id, entry) in &mut s.queue {
        if entry.phase == Phase::Running && !entry.owner_prepared {
            entry.phase = Phase::Declined;
            cancelled.push(id.clone());
        }
    }
    cancelled
}

/// `contained` must only be true when the actual adapter proved project confinement.
pub fn finish(
    home: &Path,
    request_id: &str,
    answer: Result<&str, ()>,
    contained: bool,
) -> Result<(), String> {
    transaction(home, |s| {
        if let Some(e) = s.queue.get_mut(request_id)
            && e.phase == Phase::Running
            && e.dnd_cancelled
        {
            e.phase = Phase::Checking;
            e.dnd_cancelled = false;
            e.auto_epoch = s.auto_epoch;
            return Ok(());
        }
        let snapshot = s
            .queue
            .get(request_id)
            .cloned()
            .ok_or_else(|| fail("unknown_ask"))?;
        let provider = s.rooms.get(&snapshot.room).map(|b| b.provider.clone());
        let allowed = contained
            && provider.is_some_and(|p| may_auto_run(s, &snapshot, &[p.as_str()]).is_ok());
        let auto_room = s
            .rooms
            .get(&snapshot.room)
            .is_some_and(|b| b.level == Level::Auto && b.epoch == snapshot.epoch);
        let over_cap = sent_last_hour(s, clock()) >= autonomy::AUTO_PER_HOUR;
        let e = s
            .queue
            .get_mut(request_id)
            .ok_or_else(|| fail("unknown_ask"))?;
        if e.phase != Phase::Running {
            return Err(fail("stale_ask"));
        }
        // The model can hand a draft back to the owner, never the reverse.
        let (answer, needs_owner) = match answer {
            Ok(a) => match a.trim_start().strip_prefix(crate::provider::NEEDS_OWNER) {
                Some(rest) => (Ok(rest.trim_start()), true),
                None => (Ok(a), false),
            },
            Err(()) => (Err(()), false),
        };
        match answer {
            Ok(answer)
                if text(answer, ANSWER_BYTES)
                    && entry_fresh(e, clock())
                    && s.rooms.get(&e.room).is_some_and(|b| b.epoch == e.epoch) =>
            {
                e.answer = Some(answer.to_owned());
                e.needs_owner = needs_owner;
                let hold = if needs_owner {
                    Some(Hold::HandedBack)
                } else {
                    autonomy::draft_hold(answer, looks_secret)
                }
                .or(over_cap.then_some(Hold::HourlyCap));
                e.automatic = allowed && auto_room && !e.owner_prepared && hold.is_none();
                e.phase = Phase::Review;
                let (now, received) = (clock(), e.received);
                if allowed
                    && auto_room
                    && !e.owner_prepared
                    && let Some(hold) = hold
                {
                    e.held = Some(hold.reason().to_owned());
                    let room = e.room.clone();
                    if let Some(b) = s.rooms.get_mut(&room) {
                        b.holds = b.holds.saturating_add(1);
                        if b.holds >= autonomy::HOLDS_BEFORE_DRAFT {
                            // Like Claude Code's auto mode: repeated blocks
                            // hand control back until the owner looks.
                            b.level = Level::Draft;
                            b.stepped_down = true;
                            b.holds = 0;
                        }
                    }
                }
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

pub(crate) fn looks_secret(value: &str) -> bool {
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
    json!({"id":k,"request_id":k,"room":e.room,"channel":e.channel(),"asker":e.asker,"question":e.question,
        "answer":e.answer,"at":e.time,"status":e.phase,"automatic":e.phase==Phase::Sent && e.automatic,
        "needs_owner":e.needs_owner,"held":e.held})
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
        let over_cap = sent_last_hour(s, clock()) >= autonomy::AUTO_PER_HOUR;
        let e = s
            .queue
            .get_mut(request_id)
            .ok_or_else(|| fail("unknown_ask"))?;
        if e.phase != Phase::Review || !entry_fresh(e, clock()) {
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
        // A muted channel sends nothing, not even an owner-approved draft.
        if entry_muted(&s.muted_channels, e) {
            return if automatic {
                Ok(false)
            } else {
                Err(fail("channel_muted"))
            };
        }
        if automatic
            && (edit.is_some()
                || e.needs_owner
                || b.level != Level::Auto
                || over_cap
                || s.paused
                || s.presence_mode == "dnd"
                || !e.automatic
                || e.auto_epoch != s.auto_epoch
                || autonomy::decide(&b.rules, &b.trusted, &e.asker, &e.question) != Effect::Allow)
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
                || !entry_fresh(e, clock())
                || s.paused_rooms.contains(&e.room)
                || entry_muted(&s.muted_channels, e)
                || !s.rooms.get(&e.room).is_some_and(|b| {
                    b.epoch == e.epoch
                        && (!automatic
                            || (!s.paused
                                && s.presence_mode != "dnd"
                                && b.level == Level::Auto
                                && e.auto_epoch == s.auto_epoch
                                && autonomy::decide(&b.rules, &b.trusted, &e.asker, &e.question)
                                    == Effect::Allow))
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
            if !automatic {
                s.memory.approved(request_id, body);
            }
            e.phase = Phase::Sent;
            if automatic {
                let room = e.room.clone();
                let now = clock();
                s.auto_sent.retain(|t| now.saturating_sub(*t) < 3600);
                s.auto_sent.push(now);
                if let Some(b) = s.rooms.get_mut(&room) {
                    b.holds = 0;
                }
            }
            let auto = e.automatic;
            count(s, clock(), |t| {
                t.sent += 1;
                t.automatic += u64::from(auto);
            });
            Ok(true)
        })
    })
}

/// Providers the owner cleared for unattended use, with the version each was
/// cleared at. Unreadable state clears none.
pub(crate) fn cleared(home: &Path) -> crate::provider::Cleared {
    transaction(home, |s| Ok(s.providers_cleared.clone())).unwrap_or_default()
}

/// The owner's global pause. Unreadable state counts as paused.
pub(crate) fn paused(home: &Path) -> bool {
    transaction(home, |s| Ok(s.paused)).unwrap_or(true)
}

/// Mute or unmute one channel for this owner's pigeon. `channel` is a
/// resolved channel ID (`#general`'s is the room ID). Local only.
pub(crate) fn set_channel_mute(
    home: &Path,
    room: &str,
    channel: &str,
    muted: bool,
) -> Result<(), String> {
    if !id(room, 32) {
        return Err(fail("invalid_room"));
    }
    if !id(channel, 32) {
        return Err(fail("invalid_channel"));
    }
    transaction(home, |s| {
        let held = channel_muted(&s.muted_channels, room, channel);
        if muted && !held {
            if s.muted_channels.values().map(BTreeSet::len).sum::<usize>() >= MAX_MUTED_CHANNELS {
                return Err(fail("too_many_muted_channels"));
            }
            s.muted_channels
                .entry(room.to_owned())
                .or_default()
                .insert(channel.to_owned());
        } else if !muted && held {
            if let Some(set) = s.muted_channels.get_mut(room) {
                set.remove(channel);
                if set.is_empty() {
                    s.muted_channels.remove(room);
                }
            }
            // Older marks are already outside the freshness window.
            let now = clock();
            for marks in s.unmuted_channels.values_mut() {
                marks.retain(|_, t| now.saturating_sub(*t) <= EXPIRY);
            }
            s.unmuted_channels.retain(|_, marks| !marks.is_empty());
            s.unmuted_channels
                .entry(room.to_owned())
                .or_default()
                .insert(channel.to_owned(), now);
        }
        Ok(())
    })
}

/// Channel IDs muted in `room`.
pub(crate) fn muted_channels(home: &Path, room: &str) -> Result<BTreeSet<String>, String> {
    transaction(home, |s| {
        Ok(s.muted_channels.get(room).cloned().unwrap_or_default())
    })
}

/// IPC `channel_mute` / `channel_unmute`. `channels` reads the room's channel
/// list (the daemon passes the local, read-only `channels` room operation);
/// nothing is sent to the room.
pub(crate) fn channel_mute(
    home: &Path,
    req: &Value,
    channels: impl FnOnce(&Value) -> Result<Value, String>,
) -> Result<Value, String> {
    let muted = match req["op"].as_str() {
        Some("channel_mute") => true,
        Some("channel_unmute") => false,
        _ => return Err(fail("invalid_request")),
    };
    let room = match req.get("room") {
        Some(Value::String(r)) if r != "local" => r.as_str(),
        _ => return Err(fail("invalid")),
    };
    let key = match req.get("channel") {
        Some(Value::String(k)) if !k.is_empty() && k.len() <= 128 => k.as_str(),
        _ => return Err(fail("invalid_channel")),
    };
    let list = channels(&json!({"op":"channels","room":room}))?;
    let row = find_channel(&list, key).ok_or_else(|| fail("unknown_channel"))?;
    let channel = row["id"].as_str().ok_or_else(|| fail("unknown_channel"))?;
    set_channel_mute(home, room, channel, muted)?;
    Ok(json!({"room":room,"channel":channel,"name":row["name"],"muted":muted}))
}

/// Add each channel's local `muted` flag to a `channels` reply.
pub(crate) fn with_mutes(home: &Path, mut list: Value) -> Result<Value, String> {
    let Some(room) = list["room"].as_str() else {
        return Ok(list);
    };
    let muted = muted_channels(home, room)?;
    if let Some(rows) = list["channels"].as_array_mut() {
        for row in rows {
            let on = row["id"].as_str().is_some_and(|c| muted.contains(c));
            row["muted"] = json!(on);
        }
    }
    Ok(list)
}

/// By exact ID, or by name ignoring case and a leading `#`, as the room does.
fn find_channel<'a>(list: &'a Value, key: &str) -> Option<&'a Value> {
    let rows = list["channels"].as_array()?;
    let name = key.strip_prefix('#').unwrap_or(key);
    rows.iter().find(|c| c["id"] == key).or_else(|| {
        rows.iter().find(|c| {
            c["name"]
                .as_str()
                .is_some_and(|n| pigeon_room_wire::same_name(n, name))
        })
    })
}

pub fn request(home: &Path, req: &Value) -> Result<Value, String> {
    let op = raw(req, "op")?;
    transaction(home, |s| match op {
        "presence" => {
            if let Some(value) = req.get("status") {
                let status = value.as_str().ok_or_else(|| fail("invalid_request"))?;
                if status.len() > 160 || status.chars().any(char::is_control) {
                    return Err(fail("invalid_request"));
                }
                s.presence_status = status.to_owned();
            }
            let mut cancelled = Vec::new();
            if let Some(value) = req.get("mode") {
                let mode = value
                    .as_str()
                    .filter(|m| matches!(*m, "available" | "dnd" | "auto"))
                    .ok_or_else(|| fail("invalid_request"))?;
                if mode == "dnd" && s.presence_mode != "dnd" {
                    let previous_epoch = s.auto_epoch;
                    s.auto_epoch = s.auto_epoch.saturating_add(1);
                    for (id, e) in &mut s.queue {
                        if matches!(e.phase, Phase::Checking | Phase::Review) {
                            e.dnd_held = true;
                            if e.auto_epoch == previous_epoch {
                                e.auto_epoch = s.auto_epoch;
                            }
                        }
                        if e.phase == Phase::Publishing && e.automatic {
                            e.phase = Phase::Checking;
                            e.answer = None;
                            e.dnd_held = true;
                            if e.auto_epoch == previous_epoch {
                                e.auto_epoch = s.auto_epoch;
                            }
                        }
                        if e.phase == Phase::Running && !e.owner_prepared {
                            e.dnd_held = true;
                            e.dnd_cancelled = true;
                            cancelled.push(id.clone());
                        }
                    }
                }
                s.presence_mode = mode.to_owned();
            }
            Ok(
                json!({"status":s.presence_status,"mode":if s.presence_mode.is_empty() {"available"} else {&s.presence_mode},"working":s.queue.values().any(|e| e.phase == Phase::Running),"cancelled":cancelled}),
            )
        }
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
                out.into_iter()
                    .map(|(k, e)| {
                        let mut row = expose(k, e);
                        // Waiting here is local state; the asker is never told.
                        row["channel_muted"] = json!(entry_muted(&s.muted_channels, e));
                        row
                    })
                    .collect(),
            ))
        }
        "ask_stats" => Ok(stats(&s.tally, clock())),
        "project_save" | "project_remove" => projects::change(s, req),
        "ask_settings" => {
            let room = raw(req, "room")?;
            let binding = s.rooms.get(room);
            Ok(
                json!({"configured":binding.is_some(),"provider":binding.map(|b| &b.provider),
                    "projects":binding.map(|b| &b.projects), "library":projects::library(s),
                    "project":binding.map(|b| &b.project),"trusted":binding.map(|b| b.trusted.as_slice()).unwrap_or_default(),
                    "profile":binding.map(|b| &b.profile),
                    "paused":s.paused,"room_paused":s.room_paused(room)}),
            )
        }
        "ask_binding" => {
            let room = raw(req, "room")?;
            let provider = raw(req, "provider")?;
            if !id(room, 32) || crate::provider::get(provider).is_err() {
                return Err(fail("invalid_binding"));
            }
            let (names, first) = match (req.get("projects"), req.get("project")) {
                (Some(list), None) => {
                    let names: Vec<String> = serde_json::from_value(list.clone())
                        .map_err(|_| fail("invalid_binding"))?;
                    if names.is_empty() {
                        let cancelled = projects::invalidate(s, room);
                        s.rooms.remove(room);
                        return Ok(json!({"configured":false,"cancelled":cancelled}));
                    }
                    let roots = projects::resolve(&s.projects, &names)?;
                    if !roots.iter().all(|r| r.folder.current()) {
                        return Err(fail("invalid_folder"));
                    }
                    (names, roots[0].folder.clone())
                }
                (None, Some(Value::String(path))) => (
                    vec![],
                    projects::Folder::open(path).map_err(|_| fail("invalid_binding"))?,
                ),
                _ => return Err(fail("invalid_binding")),
            };
            if s.rooms.len() >= 64 && !s.rooms.contains_key(room) {
                return Err(fail("too_many_bindings"));
            }
            let profile = s
                .rooms
                .get(room)
                .filter(|b| b.provider == provider)
                .map(|b| b.profile.clone())
                .unwrap_or_default();
            let epoch = s.rooms.get(room).map_or(1, |b| b.epoch.saturating_add(1));
            let cancelled = projects::invalidate(s, room);
            s.rooms.insert(
                room.to_owned(),
                Binding {
                    projects: names,
                    project: first.path,
                    project_dev: first.dev,
                    project_ino: first.ino,
                    provider: provider.to_owned(),
                    profile,
                    epoch,
                    trusted: Vec::new(),
                    // A new provider or project starts with autonomy off.
                    level: Level::Ask,
                    rules: Vec::new(),
                    holds: 0,
                    stepped_down: false,
                },
            );
            Ok(json!({"configured":true,"cancelled":cancelled}))
        }
        "ask_profile_set" => {
            let room = raw(req, "room")?;
            if !id(room, 32) {
                return Err(fail("invalid_room"));
            }
            let b = s.rooms.get_mut(room).ok_or_else(|| fail("unbound_room"))?;
            b.profile = RoomProfile::parse(req, &b.provider)?;
            Ok(json!({"saved":true}))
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
            s.memory.forget(room);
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
                cancelled = stop_automatic(s);
                let n = cancelled.len() as u64;
                count(s, clock(), |t| t.declined += n);
            }
            s.paused = paused;
            Ok(json!({"paused":s.paused,"cancelled":cancelled}))
        }
        "ask_review" if raw(req, "decision")? == "prepare" => {
            let key = raw(req, "request_id")?;
            let e = s.queue.get_mut(key).ok_or_else(|| fail("unknown_ask"))?;
            if e.phase != Phase::Checking || !entry_fresh(e, clock()) {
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
        "autonomy_get" => {
            let room = req.get("room").and_then(Value::as_str);
            let rooms: Vec<Value> = s
                .rooms
                .iter()
                .filter(|(id, _)| room.is_none_or(|r| r == id.as_str()))
                .map(|(id, b)| {
                    json!({"room":id,"provider":b.provider,"level":b.level,"rules":b.rules,
                        "holds":b.holds,"stepped_down":b.stepped_down,
                        "provider_cleared":s.providers_cleared.contains_key(&b.provider)})
                })
                .collect();
            Ok(
                json!({"paused":s.paused,"cleared":s.providers_cleared,"rooms":rooms,
                "sent_last_hour":sent_last_hour(s, clock()),
                "cap_per_hour":autonomy::AUTO_PER_HOUR}),
            )
        }
        "autonomy_set" => {
            let room = raw(req, "room")?;
            let level = match req.get("level") {
                None => None,
                Some(v) => Some(
                    serde_json::from_value::<Level>(v.clone())
                        .map_err(|_| fail("invalid_level"))?,
                ),
            };
            let rules = req.get("rules").map(autonomy::parse_rules).transpose()?;
            if level.is_none() && rules.is_none() {
                return Err(fail("invalid_request"));
            }
            let b = s.rooms.get_mut(room).ok_or_else(|| fail("unbound_room"))?;
            if let Some(level) = level {
                b.level = level;
            }
            if let Some(rules) = rules {
                b.rules = rules;
            }
            b.holds = 0;
            b.stepped_down = false;
            let (level, rules) = (b.level, b.rules.clone());
            // Any change stops automatic work already under way.
            let cancelled = stop_automatic(s);
            Ok(json!({"level":level,"rules":rules,"cancelled":cancelled}))
        }
        _ => Err(fail("unsupported_ask_operation")),
    })
}

/// Clear or unclear a provider for unattended runs. Reads the installed
/// version first, outside the state lock, because detection runs the CLI.
fn clear_provider(home: &Path, req: &Value) -> Result<Value, String> {
    let provider = raw(req, "provider")?;
    let enabled = req
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| fail("invalid_request"))?;
    let version = if enabled {
        if req.get("accept") != Some(&Value::Bool(true)) {
            return Err(fail("confirm_unattended"));
        }
        let ready = crate::provider::get(provider)?.detect();
        if !ready.installed || ready.signed_in != Some(true) {
            return Err(fail("provider_not_ready"));
        }
        Some(
            ready
                .version
                .ok_or_else(|| fail("provider_version_unknown"))?,
        )
    } else {
        None
    };
    transaction(home, |s| {
        let cancelled = stop_automatic(s);
        match &version {
            Some(v) => {
                s.providers_cleared.insert(provider.to_owned(), v.clone());
            }
            None => {
                s.providers_cleared.remove(provider);
            }
        }
        Ok(json!({"provider":provider,"cleared":version,"cancelled":cancelled}))
    })
}

/// Owner socket actions go through this entry. The wire cannot call it.
pub(crate) fn owner_request(home: &Path, req: &Value) -> Result<Value, String> {
    if req["op"] == "autonomy_provider" {
        let result = clear_provider(home, req)?;
        cancel_jobs(&result["cancelled"]);
        return Ok(json!({"provider":result["provider"],"cleared":result["cleared"]}));
    }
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
    if matches!(req["op"].as_str(), Some("project_save" | "ask_binding")) {
        cancel_jobs(&result["cancelled"]);
        return Ok(if req["op"] == "project_save" {
            json!({"saved":true})
        } else {
            json!({"configured":result["configured"]})
        });
    }
    if req["op"] == "presence" {
        cancel_jobs(&result["cancelled"]);
        let presence =
            json!({"status":result["status"],"mode":result["mode"],"working":result["working"]});
        let _ = crate::ipc::rooms(home, &json!({"op":"presence_set","presence":presence}));
        return Ok(presence);
    }
    if req["op"] == "ask_pause" || req["op"] == "ask_clear" {
        cancel_jobs(&result["cancelled"]);
        return Ok(if req["op"] == "ask_clear" {
            json!({"cleared":true,"removed":result["removed"]})
        } else if req.get("room").is_some() {
            json!({"room":result["room"],"paused":result["paused"]})
        } else {
            json!({"paused":result["paused"]})
        });
    }
    if req["op"] == "autonomy_set" {
        cancel_jobs(&result["cancelled"]);
        return Ok(json!({"level":result["level"],"rules":result["rules"]}));
    }
    if req["op"] == "ask_review" && req["decision"] == "decline" {
        let _ = crate::provider::request(&json!({"op":"cancel","request_id":req["request_id"]}));
    }
    Ok(result)
}

fn cancel_jobs(ids: &Value) {
    for id in ids.as_array().into_iter().flatten() {
        let _ = crate::provider::request(&json!({"op":"cancel","request_id":id}));
    }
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
                if entry.dnd_cancelled {
                    entry.phase = Phase::Checking;
                    entry.dnd_cancelled = false;
                    entry.auto_epoch = s.auto_epoch;
                } else {
                    entry.phase = Phase::Failed;
                    failed += 1;
                }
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
            if let Ok(p) = request(&home, &json!({"op":"presence"})) {
                let _ = crate::ipc::rooms(
                    &home,
                    &json!({"op":"presence_set","presence":{"status":p["status"],"mode":p["mode"],"working":p["working"]}}),
                );
            }
            let rooms = transaction(&home, |s| Ok(s.rooms.keys().cloned().collect::<Vec<_>>()))
                .unwrap_or_default();
            if !rooms.is_empty() {
                let _ = flush_receipts(&home, |req| crate::ipc::rooms(&home, req).map(|_| ()));
                let deferred = transaction(&home, |s| {
                    Ok(s.queue
                        .iter()
                        .filter(|(_, e)| {
                            s.presence_mode != "dnd"
                                && e.dnd_held
                                && e.phase == Phase::Review
                                && e.automatic
                                && e.auto_epoch == s.auto_epoch
                        })
                        .map(|(id, _)| id.clone())
                        .collect::<Vec<_>>())
                })
                .unwrap_or_default();
                for id in deferred {
                    let _ = publish(&home, &id, true, None, |reply| send_reply(&home, reply));
                }
                if probed.is_none_or(|last| last.elapsed() >= std::time::Duration::from_secs(20)) {
                    let cleared =
                        transaction(&home, |s| Ok(s.providers_cleared.clone())).unwrap_or_default();
                    automatic = crate::provider::automatic_providers(&cleared);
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
                                // Messages from peers without channels belong to #general.
                                let channel = row["channel"].as_str().unwrap_or(key);
                                let _ = enqueue_verified_in(
                                    &home, id, key, channel, author, body, time,
                                );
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
                        let cleared = transaction(&ask_home, |s| Ok(s.providers_cleared.clone()))
                            .unwrap_or_default();
                        let safe_auto =
                            crate::provider::automatic_provider_ready(&job.provider, &cleared);
                        let answer = crate::provider::request_if_authorized(
                            &json!({"op":"ask","request_id":job.request_id,
                                "provider":job.provider,"project":job.project,"question":job.question,"memory":job.memory,
                                "profile":job.profile}),
                            &job.sources,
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
                                same_project && job.sources.iter().all(|r| r.folder.current())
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
                                                        && may_auto_run(
                                                            s,
                                                            e,
                                                            &[job.provider.as_str()],
                                                        )
                                                        .is_ok()))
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
    const OTHER_ROOM: &str = "77777777777777777777777777777777";

    fn bind(home: &Path, room: &str) {
        request(
            home,
            &json!({"op":"ask_binding","room":room,"provider":"codex","project":home}),
        )
        .unwrap();
    }
    #[test]
    fn room_profile_is_local_persistent_and_validated() {
        let home = tempfile::tempdir().unwrap();
        let project = fs::canonicalize(home.path()).unwrap();
        request(
            home.path(),
            &json!({"op":"ask_binding","room":ROOM,
            "provider":"codex","project":project}),
        )
        .unwrap();
        request(
            home.path(),
            &json!({"op":"ask_profile_set","room":ROOM,
            "prompt":"Be concise","model":"gpt-5-codex","effort":"high","summary":"none","verbosity":"low"}),
        )
        .unwrap();
        let settings = request(home.path(), &json!({"op":"ask_settings","room":ROOM})).unwrap();
        assert_eq!(settings["profile"]["prompt"], "Be concise");
        assert_eq!(settings["profile"]["model"], "gpt-5-codex");
        assert_eq!(settings["profile"]["effort"], "high");
        request(
            home.path(),
            &json!({"op":"ask_trust","room":ROOM,"member":PEER,"enabled":true}),
        )
        .unwrap();
        assert!(enqueue_verified(home.path(), ID, ROOM, PEER, "Question", clock()).unwrap());
        request(
            home.path(),
            &json!({"op":"ask_review","request_id":ID,"decision":"prepare"}),
        )
        .unwrap();
        let job = next(home.path(), &[]).unwrap().unwrap();
        assert_eq!(job.profile["model"], "gpt-5-codex");
        assert_eq!(job.profile["effort"], "high");
        assert_eq!(job.profile["summary"], "none");
        assert_eq!(job.profile["verbosity"], "low");
        assert!(
            request(
                home.path(),
                &json!({"op":"ask_profile_set","room":ROOM,
            "prompt":"","model":"--evil","effort":"high"})
            )
            .is_err()
        );
        assert!(
            request(
                home.path(),
                &json!({"op":"ask_profile_set","room":ROOM,
            "prompt":"","model":"ok","effort":"unbounded"})
            )
            .is_err()
        );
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

    fn level(home: &Path, level: &str) {
        request(
            home,
            &json!({"op":"autonomy_set","room":ROOM,"level":level}),
        )
        .unwrap();
    }
    fn ask(home: &Path, id: &str, question: &str) {
        assert!(enqueue_verified(home, id, ROOM, PEER, question, clock()).unwrap());
    }
    fn inbox(home: &Path) -> Value {
        request(home, &json!({"op":"ask_inbox"})).unwrap()
    }

    #[test]
    fn dnd_holds_requests_and_auto_obeys_existing_rules() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        trust(&home);
        level(&home, "auto");
        request(
            &home,
            &json!({"op":"presence","mode":"dnd","status":"In a meeting"}),
        )
        .unwrap();
        ask(&home, ID, "How many tests pass?");
        assert!(next(&home, &["codex"]).unwrap().is_none());
        transaction(&home, |s| {
            s.queue.get_mut(ID).unwrap().time = clock() - EXPIRY - 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(inbox(&home)[0]["status"], "checking");
        request(&home, &json!({"op":"presence","mode":"auto"})).unwrap();
        assert_eq!(next(&home, &["codex"]).unwrap().unwrap().request_id, ID);
        finish(&home, ID, Ok("Forty"), true).unwrap();
        assert!(publish(&home, ID, true, None, |_| Ok(())).unwrap());
        assert_eq!(
            request(&home, &json!({"op":"presence"})).unwrap()["status"],
            "In a meeting"
        );
        assert!(request(&home, &json!({"op":"presence","mode":"invalid"})).is_err());
    }

    #[test]
    fn dnd_cancels_inflight_and_requeues_without_publishing() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        trust(&home);
        level(&home, "auto");
        ask(&home, ID, "How many tests pass?");
        assert!(next(&home, &["codex"]).unwrap().is_some());
        let state = request(&home, &json!({"op":"presence","mode":"dnd"})).unwrap();
        assert_eq!(state["cancelled"], json!([ID]));
        finish(&home, ID, Ok("Old answer"), true).unwrap();
        assert_eq!(inbox(&home)[0]["status"], "checking");
        assert!(next(&home, &["codex"]).unwrap().is_none());
        request(&home, &json!({"op":"presence","mode":"available"})).unwrap();
        assert!(next(&home, &["codex"]).unwrap().is_some());
    }

    #[test]
    fn auto_presence_does_not_grant_autonomy() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        trust(&home);
        request(&home, &json!({"op":"presence","mode":"auto"})).unwrap();
        ask(&home, ID, "How many tests pass?");
        assert!(next(&home, &["codex"]).unwrap().is_none());
    }

    #[test]
    fn dnd_does_not_restore_a_revoked_automatic_request() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        trust(&home);
        level(&home, "auto");
        ask(&home, ID, "How many tests pass?");
        request(&home, &json!({"op":"ask_pause","paused":true})).unwrap();
        request(&home, &json!({"op":"presence","mode":"dnd"})).unwrap();
        request(&home, &json!({"op":"ask_pause","paused":false})).unwrap();
        request(&home, &json!({"op":"presence","mode":"auto"})).unwrap();
        assert!(next(&home, &["codex"]).unwrap().is_none());
    }

    #[test]
    fn dnd_defers_an_automatic_answer_without_sending_twice() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        trust(&home);
        level(&home, "auto");
        ask(&home, ID, "How many tests pass?");
        next(&home, &["codex"]).unwrap().unwrap();
        finish(&home, ID, Ok("Forty"), true).unwrap();
        request(&home, &json!({"op":"presence","mode":"dnd"})).unwrap();
        assert!(!publish(&home, ID, true, None, |_| panic!()).unwrap());
        request(&home, &json!({"op":"presence","mode":"auto"})).unwrap();
        assert!(publish(&home, ID, true, None, |_| Ok(())).unwrap());
        assert!(publish(&home, ID, true, None, |_| panic!()).is_err());
    }

    #[test]
    fn automatic_is_logged_and_pause_prevents_publishing() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        trust(&home);
        level(&home, "auto");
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
    fn a_draft_the_pigeon_hands_back_is_never_sent_automatically() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        trust(&home);
        let marked = format!(
            "  {} Asks me to deploy; over to you.",
            crate::provider::NEEDS_OWNER
        );
        queue(&home, &marked, true);
        assert!(!publish(&home, ID, true, None, |_| panic!()).unwrap());
        let inbox = request(&home, &json!({"op":"ask_inbox"})).unwrap();
        assert_eq!(inbox[0]["needs_owner"], true);
        assert_eq!(inbox[0]["answer"], "Asks me to deploy; over to you.");
        // The owner can still read it and choose to send their own words.
        assert!(publish(&home, ID, false, Some("Not today."), |_| Ok(())).unwrap());
    }

    #[test]
    fn ask_level_never_runs_on_its_own_even_for_trusted_teammates() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        trust(&home);
        ask(&home, ID, "Are tests green?");
        assert!(next(&home, &["codex"]).unwrap().is_none());
        assert!(inbox(&home)[0]["held"].is_null());
    }

    #[test]
    fn draft_level_runs_alone_but_the_owner_still_sends() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        trust(&home);
        level(&home, "draft");
        ask(&home, ID, "Are tests green?");
        assert!(next(&home, &[]).unwrap().is_none(), "provider not cleared");
        assert_eq!(next(&home, &["codex"]).unwrap().unwrap().request_id, ID);
        finish(&home, ID, Ok("Forty pass."), true).unwrap();
        assert!(!publish(&home, ID, true, None, |_| panic!()).unwrap());
        assert!(publish(&home, ID, false, None, |_| Ok(())).unwrap());
    }

    #[test]
    fn auto_level_holds_actions_unruled_askers_and_risky_drafts() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        level(&home, "auto");
        // No rules and not trusted: waits, and says why.
        ask(&home, ID, "Are tests green?");
        assert!(next(&home, &["codex"]).unwrap().is_none());
        assert_eq!(inbox(&home)[0]["held"], Hold::Rule.reason());
        trust(&home); // bumps the epoch; old asks stay with the owner
        level(&home, "auto");
        let action = "dddddddddddddddddddddddddddddddd";
        ask(&home, action, "Please deploy main");
        assert!(next(&home, &["codex"]).unwrap().is_none());
        let held = inbox(&home);
        let row = held
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == action)
            .unwrap();
        assert_eq!(row["held"], Hold::Action.reason());
        let link = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
        ask(&home, link, "Where are the docs?");
        assert_eq!(next(&home, &["codex"]).unwrap().unwrap().request_id, link);
        finish(&home, link, Ok("At https://example.org"), true).unwrap();
        assert!(!publish(&home, link, true, None, |_| panic!()).unwrap());
        let held = inbox(&home);
        let row = held
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == link)
            .unwrap();
        assert_eq!(row["held"], Hold::Link.reason());
    }

    #[test]
    fn deny_rules_win_and_repeated_holds_step_auto_down_to_draft() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        request(
            &home,
            &json!({"op":"autonomy_set","room":ROOM,"level":"auto","rules":[
                {"effect":"allow","who":"member"},
                {"effect":"deny","contains":["salary"]}
            ]}),
        )
        .unwrap();
        ask(&home, ID, "What is the salary budget?");
        assert!(next(&home, &["codex"]).unwrap().is_none());
        for n in 0..autonomy::HOLDS_BEFORE_DRAFT {
            let id = format!("{:032x}", n + 1);
            ask(&home, &id, "Status?");
            assert_eq!(next(&home, &["codex"]).unwrap().unwrap().request_id, id);
            finish(&home, &id, Ok("Ask sam@example.org"), true).unwrap();
        }
        let got = request(&home, &json!({"op":"autonomy_get","room":ROOM})).unwrap();
        assert_eq!(got["rooms"][0]["level"], "draft");
        assert_eq!(got["rooms"][0]["stepped_down"], true);
    }

    #[test]
    fn hourly_cap_and_rebinding_turn_automatic_sending_off() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        trust(&home);
        level(&home, "auto");
        transaction(&home, |s| {
            s.auto_sent = vec![clock(); autonomy::AUTO_PER_HOUR];
            Ok(())
        })
        .unwrap();
        ask(&home, ID, "Status?");
        assert!(next(&home, &["codex"]).unwrap().is_some());
        finish(&home, ID, Ok("Green."), true).unwrap();
        assert!(!publish(&home, ID, true, None, |_| panic!()).unwrap());
        assert_eq!(inbox(&home)[0]["held"], Hold::HourlyCap.reason());
        bind(&home, ROOM);
        let got = request(&home, &json!({"op":"autonomy_get"})).unwrap();
        assert_eq!(got["rooms"][0]["level"], "ask");
        assert!(
            request(
                &home,
                &json!({"op":"autonomy_set","room":ROOM,"rules":[{"effect":"yes"}]})
            )
            .is_err()
        );
        assert!(
            request(
                &home,
                &json!({"op":"autonomy_set","room":ROOM,"level":"yolo"})
            )
            .is_err()
        );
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
    fn secret_looking_questions_wait_for_the_owner() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        trust(&home);
        let q = "Where do we load the .env password from?";
        assert!(enqueue_verified(&home, ID, ROOM, PEER, q, clock()).unwrap());
        // Trusted and the provider can run automatically, but no automatic draft.
        assert!(next(&home, &["codex"]).unwrap().is_none());
        let inbox = request(&home, &json!({"op":"ask_inbox"})).unwrap();
        assert_eq!(inbox.as_array().unwrap().len(), 1);
        request(
            &home,
            &json!({"op":"ask_review","request_id":ID,"decision":"prepare"}),
        )
        .unwrap();
        assert!(next(&home, &["codex"]).unwrap().is_some());
        finish(&home, ID, Ok("In config/load.rs"), true).unwrap();
        // Even once drafted it never goes out without the owner.
        assert!(!publish(&home, ID, true, None, |_| panic!()).unwrap());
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

    /// Trust a member in a room that answers on its own (level auto).
    fn trust_in(home: &Path, room: &str, member: &str) {
        request(
            home,
            &json!({"op":"ask_trust","room":room,"member":member,"enabled":true}),
        )
        .unwrap();
        request(
            home,
            &json!({"op":"autonomy_set","room":room,"level":"auto"}),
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
            &[],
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
        assert!(enqueue_verified(&home, ID, ROOM, PEER, "How many tests pass?", clock()).unwrap());
        assert_eq!(next(&home, &["codex"]).unwrap().unwrap().request_id, ID);
        finish(&home, ID, Ok("Forty"), true).unwrap();
        assert!(publish(&home, ID, true, None, |_| Ok(())).unwrap());
        assert_eq!(
            request(&home, &json!({"op":"ask_log","room":ROOM}))
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            1
        );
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

    const WEB: &str = "99999999999999999999999999999999";
    const OPS: &str = "88888888888888888888888888888888";

    fn mute(home: &Path, channel: &str, muted: bool) {
        set_channel_mute(home, ROOM, channel, muted).unwrap();
    }
    fn ask_in(home: &Path, request_id: &str, channel: &str, at: u64) -> bool {
        enqueue_verified_in(home, request_id, ROOM, channel, PEER, "Which test?", at).unwrap()
    }
    /// The channel list the room reports for `ROOM`.
    fn listing(req: &Value) -> Result<Value, String> {
        assert_eq!(*req, json!({"op":"channels","room":ROOM}));
        Ok(json!({"room":ROOM,"owner":false,"version":3,"channels":[
            {"id":ROOM,"name":"general","category":null,"archived":false,"general":true,"position":1},
            {"id":WEB,"name":"Web","category":null,"archived":false,"general":false,"position":2},
            {"id":OPS,"name":"ops","category":null,"archived":true,"general":false,"position":3}]}))
    }

    #[test]
    fn muted_channel_never_wakes_the_pigeon_but_others_do() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        trust(&home);
        level(&home, "auto");
        mute(&home, WEB, true);
        // More muted mentions than the per-peer rate: none count against it.
        for n in 0..=PEER_RATE {
            assert!(!ask_in(&home, &format!("{n:032x}"), WEB, clock()));
        }
        assert_eq!(
            request(&home, &json!({"op":"ask_inbox"})).unwrap(),
            json!([])
        );
        assert!(next(&home, &["codex"]).unwrap().is_none());
        // Another channel and #general still wake it.
        let other = "dddddddddddddddddddddddddddddddd";
        assert!(ask_in(&home, other, OPS, clock()));
        assert!(enqueue_verified(&home, ID, ROOM, PEER, "In general?", clock()).unwrap());
        let inbox = request(&home, &json!({"op":"ask_inbox"})).unwrap();
        let channels = inbox
            .as_array()
            .unwrap()
            .iter()
            .map(|e| (e["channel"].clone(), e["channel_muted"].clone()))
            .collect::<Vec<_>>();
        assert!(channels.contains(&(json!(OPS), json!(false))));
        assert!(channels.contains(&(json!(ROOM), json!(false))));
        let first = next(&home, &["codex"]).unwrap().unwrap();
        assert!([other, ID].contains(&first.request_id.as_str()));
    }

    #[test]
    fn queued_work_waits_while_muted_and_unmute_resumes_it() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        trust(&home);
        level(&home, "auto");
        assert!(ask_in(&home, ID, WEB, clock()));
        mute(&home, WEB, true);
        // Owner preparation does not run it while muted either.
        request(
            &home,
            &json!({"op":"ask_review","request_id":ID,"decision":"prepare"}),
        )
        .unwrap();
        assert!(next(&home, &["codex"]).unwrap().is_none());
        let inbox = request(&home, &json!({"op":"ask_inbox"})).unwrap();
        assert_eq!(
            (
                inbox[0]["status"].clone(),
                inbox[0]["channel_muted"].clone()
            ),
            (json!("checking"), json!(true))
        );
        // A mention sent while muted.
        let missed = "dddddddddddddddddddddddddddddddd";
        let during = clock();
        assert!(!ask_in(&home, missed, WEB, during));
        mute(&home, WEB, false);
        // Unmuting never wakes on what was sent while muted...
        assert!(!ask_in(&home, missed, WEB, during));
        // ...but queued work continues, and later mentions are accepted.
        assert_eq!(next(&home, &["codex"]).unwrap().unwrap().request_id, ID);
        transaction(&home, |s| {
            s.unmuted_channels
                .get_mut(ROOM)
                .unwrap()
                .insert(WEB.into(), during - 5);
            Ok(())
        })
        .unwrap();
        assert!(ask_in(
            &home,
            "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
            WEB,
            during - 1
        ));
        // Expired work stays expired after unmute.
        let old = "ffffffffffffffffffffffffffffffff";
        assert!(!ask_in(&home, old, WEB, clock() - EXPIRY - 1));
    }

    #[test]
    fn muted_channel_sends_nothing_even_after_approval() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        bind(&home, ROOM);
        trust(&home);
        level(&home, "auto");
        assert!(ask_in(&home, ID, WEB, clock()));
        assert_eq!(next(&home, &["codex"]).unwrap().unwrap().request_id, ID);
        // Muted while the draft is running: it finishes but is held for review.
        mute(&home, WEB, true);
        finish(&home, ID, Ok("Forty"), true).unwrap();
        assert!(!publish(&home, ID, true, None, |_| panic!()).unwrap());
        assert_eq!(
            publish(&home, ID, false, None, |_| panic!()).unwrap_err(),
            "channel_muted"
        );
        // Nothing about the mute goes to the room: no receipt either.
        flush_receipts(&home, |_| panic!("a mute sends nothing")).unwrap();
        let inbox = request(&home, &json!({"op":"ask_inbox"})).unwrap();
        assert_eq!(inbox[0]["status"], "review");
        mute(&home, WEB, false);
        // A draft held by a mute needs the owner, never an automatic send.
        assert!(!publish(&home, ID, true, None, |_| panic!()).unwrap());
        assert!(
            publish(&home, ID, false, None, |r| {
                assert_eq!((r.request_id, r.room, r.body), (ID, ROOM, "Forty"));
                Ok(())
            })
            .unwrap()
        );
    }

    #[test]
    fn mute_survives_restart_and_old_state_loads() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        // A state file from before channel mutes, with a queued #general request.
        let old = json!({"rooms":{},"queue":{ID:{"room":ROOM,"asker":PEER,
            "question":"Old?","time":clock(),"received":clock(),"epoch":1,"phase":"checking",
            "answer":null,"automatic":false,"owner_prepared":false,"auto_epoch":0}},
            "paused":false,"auto_epoch":0});
        let location = home.join("teammate-requests.json");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&location)
            .unwrap();
        file.write_all(old.to_string().as_bytes()).unwrap();
        drop(file);
        assert!(muted_channels(&home, ROOM).unwrap().is_empty());
        let inbox = request(&home, &json!({"op":"ask_inbox"})).unwrap();
        assert_eq!(inbox[0]["channel"], ROOM);
        // #general itself can be muted; it is keyed by the room ID.
        mute(&home, ROOM, true);
        mute(&home, WEB, true);
        mute(&home, WEB, true);
        let inbox = request(&home, &json!({"op":"ask_inbox"})).unwrap();
        assert_eq!(inbox[0]["channel_muted"], true);
        // A restarted daemon reads the same private file.
        let saved: Value = serde_json::from_slice(&fs::read(&location).unwrap()).unwrap();
        assert_eq!(saved["muted_channels"], json!({ROOM:[WEB,ROOM]}));
        assert_eq!(
            muted_channels(&home, ROOM).unwrap(),
            BTreeSet::from([ROOM.to_owned(), WEB.to_owned()])
        );
        // A #general entry is stored without a channel, as before.
        assert!(saved["queue"][ID].get("channel").is_none());
        mute(&home, ROOM, false);
        mute(&home, WEB, false);
        let saved: Value = serde_json::from_slice(&fs::read(&location).unwrap()).unwrap();
        assert_eq!(saved["muted_channels"], json!({}));
    }

    #[test]
    fn channel_mute_resolves_names_and_only_reads_the_channel_list() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let mute_op = |req: Value| channel_mute(&home, &req, listing);
        assert_eq!(
            mute_op(json!({"op":"channel_mute","room":ROOM,"channel":"#WEB"})).unwrap(),
            json!({"room":ROOM,"channel":WEB,"name":"Web","muted":true})
        );
        // Archived channels can be muted; #general by name resolves to the room ID.
        mute_op(json!({"op":"channel_mute","room":ROOM,"channel":"ops"})).unwrap();
        mute_op(json!({"op":"channel_mute","room":ROOM,"channel":"general"})).unwrap();
        mute_op(json!({"op":"channel_unmute","room":ROOM,"channel":ROOM})).unwrap();
        let list = with_mutes(
            &home,
            listing(&json!({"op":"channels","room":ROOM})).unwrap(),
        )
        .unwrap();
        let flags = list["channels"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["muted"].as_bool().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(flags, [false, true, true]);
        for (req, code) in [
            (
                json!({"op":"channel_mute","room":ROOM,"channel":"nope"}),
                "unknown_channel",
            ),
            (json!({"op":"channel_mute","room":ROOM}), "invalid_channel"),
            (
                json!({"op":"channel_mute","room":ROOM,"channel":7}),
                "invalid_channel",
            ),
            (
                json!({"op":"channel_mute","room":ROOM,"channel":""}),
                "invalid_channel",
            ),
            (
                json!({"op":"channel_mute","room":"local","channel":"general"}),
                "invalid",
            ),
            (json!({"op":"channel_mute","channel":"general"}), "invalid"),
            (
                json!({"op":"channel_mute","room":7,"channel":"general"}),
                "invalid",
            ),
        ] {
            assert_eq!(mute_op(req).unwrap_err(), code);
        }
        // Room errors from the channel list pass through unchanged.
        assert_eq!(
            channel_mute(
                &home,
                &json!({"op":"channel_mute","room":OTHER_ROOM,"channel":"web"}),
                |_| Err("room_unavailable".into())
            )
            .unwrap_err(),
            "room_unavailable"
        );
        // A listing that is not this room's IDs cannot store a bogus key.
        assert_eq!(
            channel_mute(
                &home,
                &json!({"op":"channel_mute","room":ROOM,"channel":"web"}),
                |_| Ok(json!({"channels":[{"id":"../x","name":"web"}]}))
            )
            .unwrap_err(),
            "invalid_channel"
        );
        assert_eq!(
            set_channel_mute(&home, "ABC", WEB, true).unwrap_err(),
            "invalid_room"
        );
    }

    #[test]
    fn mute_count_is_bounded() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        for n in 0..MAX_MUTED_CHANNELS {
            set_channel_mute(&home, ROOM, &format!("{n:032x}"), true).unwrap();
        }
        assert_eq!(
            set_channel_mute(&home, ROOM, WEB, true).unwrap_err(),
            "too_many_muted_channels"
        );
        // Re-muting and unmuting still work at the limit.
        set_channel_mute(&home, ROOM, &format!("{:032x}", 0), true).unwrap();
        set_channel_mute(&home, ROOM, &format!("{:032x}", 0), false).unwrap();
        set_channel_mute(&home, ROOM, WEB, true).unwrap();
    }
}
