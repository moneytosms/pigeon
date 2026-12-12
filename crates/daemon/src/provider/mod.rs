//! The only interface allowed to invoke a local provider. Session queries
//! inspect a snapshot, never resume or send a turn to a running session.
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

mod agy;
mod claude;
mod codex;
mod fake;
mod guard;
mod opencode;
#[derive(Debug, Serialize, Clone)]
pub struct Readiness {
    pub id: String,
    pub installed: bool,
    pub version: Option<String>,
    pub signed_in: Option<bool>,
    pub sign_in: String,
    pub approval_only: bool,
}

#[derive(Debug, Serialize, Clone)]
pub struct Session {
    pub id: String,
    pub project: String,
    pub state: String,
    pub at: u64,
}

pub trait Provider: Send + Sync {
    fn detect(&self) -> Readiness;
    fn sessions(&self, project: &Path) -> Result<Vec<Session>, String>;
    fn ask(
        &self,
        project: &Path,
        question: &str,
        session_id: Option<&str>,
        cancelled: &AtomicBool,
    ) -> Result<String, String>;
}

fn adapters() -> Vec<(&'static str, &'static dyn Provider)> {
    let mut all: Vec<(&str, &dyn Provider)> = vec![
        ("claude", &claude::Adapter),
        ("codex", &codex::Adapter),
        ("opencode", &opencode::Adapter),
        ("agy", &agy::Adapter),
    ];
    if std::env::var_os("PIGEON_TEST_PROVIDER").as_deref() == Some(std::ffi::OsStr::new("1")) {
        all.push(("fake", &fake::Adapter));
    }
    all
}

type Jobs = HashMap<String, Arc<AtomicBool>>;
static JOBS: LazyLock<Mutex<Jobs>> = LazyLock::new(Default::default);

struct Job(String);
impl Drop for Job {
    fn drop(&mut self) {
        if let Ok(mut jobs) = JOBS.lock() {
            jobs.remove(&self.0);
        }
    }
}

pub(crate) fn cancel_all() {
    if let Ok(jobs) = JOBS.lock() {
        for flag in jobs.values() {
            flag.store(true, Ordering::SeqCst);
        }
    }
}

pub fn get(id: &str) -> Result<&'static dyn Provider, String> {
    adapters()
        .into_iter()
        .find(|a| a.0 == id)
        .map(|a| a.1)
        .ok_or_else(|| "provider_unavailable".into())
}

pub fn request(req: &Value) -> Result<Value, String> {
    let op = req["op"].as_str().ok_or("invalid")?;
    if op == "providers" {
        let adapters = adapters();
        let results = std::thread::scope(|scope| {
            let handles = adapters
                .iter()
                .map(|(_, adapter)| scope.spawn(move || adapter.detect()))
                .collect::<Vec<_>>();
            handles
                .into_iter()
                .map(|h| h.join().map_err(|_| "provider_unavailable"))
                .collect::<Result<Vec<_>, _>>()
        })?;
        return Ok(json!(results));
    }
    let id = match req.get("request_id") {
        None if op != "cancel" => crate::random_id()
            .map_err(|_| "unavailable")?
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
        Some(Value::String(v))
            if !v.is_empty()
                && v.len() <= 128
                && v.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b)) =>
        {
            v.clone()
        }
        _ => return Err("invalid".into()),
    };
    if op == "cancel" {
        let jobs = JOBS.lock().map_err(|_| "unavailable")?;
        let flag = jobs.get(&id).ok_or("not_found")?;
        flag.store(true, Ordering::SeqCst);
        return Ok(json!({"cancelled":true}));
    }
    let provider = req["provider"].as_str().ok_or("invalid")?;
    let adapter = get(provider)?;
    let project = match req.get("project") {
        Some(Value::String(s))
            if !s.is_empty() && s.len() <= 4096 && Path::new(s).is_absolute() =>
        {
            Path::new(s).canonicalize().map_err(|_| "invalid_project")?
        }
        None if provider == "fake" => std::env::temp_dir(),
        _ => return Err("invalid_project".into()),
    };
    if !project.is_dir() || project.parent().is_none() {
        return Err("invalid_project".into());
    }
    if op == "sessions" {
        return Ok(json!(adapter.sessions(&project)?));
    }
    let session = match op {
        "query" => Some(
            req["session_id"]
                .as_str()
                .filter(|s| !s.trim().is_empty() && s.len() <= 256)
                .ok_or("invalid_session")?,
        ),
        "ask" if req.get("session_id").is_none() => None,
        _ => return Err("invalid".into()),
    };
    let question = req["question"]
        .as_str()
        .filter(|q| !q.trim().is_empty() && q.len() <= 8192 && !q.contains('\0'))
        .ok_or("invalid_question")?;
    let flag = Arc::new(AtomicBool::new(false));
    {
        let mut jobs = JOBS.lock().map_err(|_| "unavailable")?;
        if jobs.len() >= 8 || jobs.contains_key(&id) {
            return Err("busy".into());
        }
        jobs.insert(id.clone(), flag.clone());
    }
    let _cleanup = Job(id);
    let answer = adapter.ask(&project, question, session, &flag)?;
    if flag.load(Ordering::SeqCst) {
        return Err("cancelled".into());
    }
    if answer.len() > 65536 || answer.trim().is_empty() || answer.contains('\0') {
        return Err("invalid_answer".into());
    }
    Ok(json!({"answer":answer}))
}
