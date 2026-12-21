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

mod acp;
mod agy;
mod claude;
mod codex;
mod fake;
pub(crate) mod git;
mod guard;
mod opencode;
pub(crate) mod quotas;
pub use guard::NEEDS_OWNER;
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

#[derive(Clone, Debug, Default, serde::Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct RoomProfile {
    prompt: String,
    model: String,
    effort: String,
    summary: String,
    verbosity: String,
}

impl RoomProfile {
    pub(crate) fn parse(raw: &Value, provider: &str) -> Result<Self, String> {
        let profile: Self = serde_json::from_value(raw.clone()).map_err(|_| "invalid_profile")?;
        let model = &profile.model;
        if profile.prompt.len() > 4000
            || profile.prompt.contains('\0')
            || model.len() > 96
            || model.contains("..")
            || (!model.is_empty() && !model.as_bytes()[0].is_ascii_alphanumeric())
            || !model
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            || !["", "none", "minimal", "low", "medium", "high", "xhigh"]
                .contains(&profile.effort.as_str())
            || !["", "auto", "concise", "detailed", "none"].contains(&profile.summary.as_str())
            || !["", "low", "medium", "high"].contains(&profile.verbosity.as_str())
            || (provider != "codex" && profile.options().iter().any(|(_, v)| !v.is_empty()))
        {
            return Err("invalid_profile".into());
        }
        Ok(profile)
    }
    fn options(&self) -> [(&'static str, &str); 4] {
        [
            ("model", &self.model),
            ("model_reasoning_effort", &self.effort),
            ("model_reasoning_summary", &self.summary),
            ("model_verbosity", &self.verbosity),
        ]
    }
}

#[derive(Default)]
pub struct RoomContext<'a> {
    sources: &'a [crate::asks::projects::Source],
    profile: RoomProfile,
    memory: Option<&'a Value>,
}

pub trait Provider: Send + Sync {
    // Approval-only routes must never launch a CLI from the inbox poller.
    fn supports_automatic(&self) -> bool {
        false
    }

    fn detect(&self) -> Readiness;
    fn sessions(&self, project: &Path) -> Result<Vec<Session>, String>;
    /// `board` marks an agent board run: its question is a bounded board
    /// summary, so the project-evidence step is skipped for it only.
    #[cfg(test)]
    fn ask(
        &self,
        project: &Path,
        question: &str,
        session_id: Option<&str>,
        cancelled: &AtomicBool,
        board: bool,
    ) -> Result<String, String> {
        self.ask_with_context(
            project,
            question,
            session_id,
            cancelled,
            board,
            &RoomContext::default(),
        )
    }
    fn ask_with_context(
        &self,
        project: &Path,
        question: &str,
        session_id: Option<&str>,
        cancelled: &AtomicBool,
        board: bool,
        context: &RoomContext,
    ) -> Result<String, String>;
}

fn adapters() -> Vec<(&'static str, &'static dyn Provider)> {
    let mut all: Vec<(&str, &dyn Provider)> = vec![
        ("claude", &claude::Adapter),
        ("codex", &codex::Adapter),
        ("opencode", &opencode::Adapter),
        ("agy", &agy::Adapter),
    ];
    // Generic ACP agents are approval-only and run only when the owner turns
    // one on locally; see acp.rs.
    all.extend(acp::CATALOG.iter().map(|a| (a.id, a as &dyn Provider)));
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

/// Providers the owner cleared to run with nobody watching, each bound to the
/// version that was installed when they cleared it.
pub(crate) type Cleared = std::collections::BTreeMap<String, String>;

/// An adapter may run unattended if it proves it on its own, or if the owner
/// cleared this exact installed version. An update or sign-out lapses the
/// owner's clearance. The adapter's own restrictions apply either way.
fn automatic_ready(id: &str, adapter: &dyn Provider, cleared: &Cleared) -> bool {
    let owner = cleared.get(id);
    if !adapter.supports_automatic() && owner.is_none() {
        return false;
    }
    let readiness = adapter.detect();
    readiness.installed
        && readiness.signed_in == Some(true)
        && ((adapter.supports_automatic() && !readiness.approval_only)
            || (owner.is_some() && readiness.version.as_ref() == owner))
}

pub(crate) fn automatic_providers(cleared: &Cleared) -> Vec<&'static str> {
    adapters()
        .into_iter()
        .filter_map(|(id, adapter)| automatic_ready(id, adapter, cleared).then_some(id))
        .collect()
}

pub(crate) fn automatic_provider_ready(id: &str, cleared: &Cleared) -> bool {
    get(id).is_ok_and(|adapter| automatic_ready(id, adapter, cleared))
}

pub fn request(req: &Value) -> Result<Value, String> {
    request_if_authorized(req, &[], || true)
}

/// For a queued teammate ask, check owner authorization only after the job
/// can be cancelled. Keep this gate private to trusted local daemon code.
pub(crate) fn request_if_authorized(
    req: &Value,
    sources: &[crate::asks::projects::Source],
    authorized: impl FnOnce() -> bool,
) -> Result<Value, String> {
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
        "ask" | "board" if req.get("session_id").is_none() => None,
        _ => return Err("invalid".into()),
    };
    let question = req["question"]
        .as_str()
        .filter(|q| !q.trim().is_empty() && q.len() <= 8192 && !q.contains('\0'))
        .ok_or("invalid_question")?;
    let board = op == "board";
    let context = RoomContext {
        sources,
        profile: req
            .get("profile")
            .map(|v| RoomProfile::parse(v, provider))
            .transpose()?
            .unwrap_or_default(),
        memory: req.get("memory"),
    };
    let answer = run_job(id, authorized, |flag| {
        adapter.ask_with_context(&project, question, session, flag, board, &context)
    })?;
    if answer.len() > 65536 || answer.trim().is_empty() || answer.contains('\0') {
        return Err("invalid_answer".into());
    }
    Ok(json!({"answer":answer}))
}

fn run_job<T>(
    id: String,
    authorized: impl FnOnce() -> bool,
    run: impl FnOnce(&AtomicBool) -> Result<T, String>,
) -> Result<T, String> {
    let flag = Arc::new(AtomicBool::new(false));
    {
        let mut jobs = JOBS.lock().map_err(|_| "unavailable")?;
        if jobs.len() >= 8 || jobs.contains_key(&id) {
            return Err("busy".into());
        }
        jobs.insert(id.clone(), flag.clone());
    }
    let _cleanup = Job(id);
    if !authorized() || flag.load(Ordering::SeqCst) {
        return Err("cancelled".into());
    }
    let answer = run(&flag)?;
    if flag.load(Ordering::SeqCst) {
        return Err("cancelled".into());
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_job_is_cancellable_from_its_final_authorization_check() {
        let id = "cancel-before-provider-start";
        let cancel = json!({"op":"cancel","request_id":id});

        assert_eq!(request(&cancel).unwrap_err(), "not_found");
        let result = run_job(
            id.into(),
            || {
                // The owner can decline while the queued ask checks authorization.
                // Even an authorization result computed before the decline cannot
                // cause the adapter to run after cancellation.
                assert_eq!(request(&cancel).unwrap(), json!({"cancelled":true}));
                true
            },
            |_| -> Result<(), String> { panic!("cancelled job reached provider") },
        );
        assert_eq!(result.unwrap_err(), "cancelled");
        assert_eq!(request(&cancel).unwrap_err(), "not_found");
    }

    #[test]
    fn queued_job_declined_before_registration_still_checks_authorization() {
        let id = "decline-before-registration";
        let result = run_job(
            id.into(),
            || false,
            |_| -> Result<(), String> { panic!("declined job reached provider") },
        );
        assert_eq!(result.unwrap_err(), "cancelled");
        assert_eq!(
            request(&json!({"op":"cancel","request_id":id})).unwrap_err(),
            "not_found"
        );
    }
}

#[cfg(test)]
mod automatic_capability_tests {
    use super::*;

    struct ApprovalOnly;
    impl Provider for ApprovalOnly {
        fn detect(&self) -> Readiness {
            panic!("approval-only provider must not be probed by the background poller");
        }

        fn sessions(&self, _: &Path) -> Result<Vec<Session>, String> {
            unreachable!()
        }

        fn ask_with_context(
            &self,
            _: &Path,
            _: &str,
            _: Option<&str>,
            _: &AtomicBool,
            _: bool,
            _: &RoomContext,
        ) -> Result<String, String> {
            unreachable!()
        }
    }

    #[test]
    fn background_poll_does_not_probe_approval_only_providers() {
        let none = Cleared::new();
        assert!(!automatic_ready("x", &ApprovalOnly, &none));
        for id in ["claude", "codex", "opencode", "agy"] {
            assert!(!automatic_provider_ready(id, &none));
        }
        for agent in acp::CATALOG {
            assert!(!agent.supports_automatic());
            assert!(!automatic_provider_ready(agent.id, &none));
        }
        assert!(automatic_ready("fake", &fake::Adapter, &none));
    }

    struct Signed(&'static str);
    impl Provider for Signed {
        fn detect(&self) -> Readiness {
            Readiness {
                id: "signed".into(),
                installed: true,
                version: Some(self.0.into()),
                signed_in: Some(true),
                sign_in: String::new(),
                approval_only: true,
            }
        }
        fn sessions(&self, _: &Path) -> Result<Vec<Session>, String> {
            unreachable!()
        }
        fn ask_with_context(
            &self,
            _: &Path,
            _: &str,
            _: Option<&str>,
            _: &AtomicBool,
            _: bool,
            _: &RoomContext,
        ) -> Result<String, String> {
            unreachable!()
        }
    }

    #[test]
    fn owner_clearance_is_bound_to_the_installed_version() {
        let cleared = Cleared::from([("signed".to_string(), "2.0".to_string())]);
        assert!(automatic_ready("signed", &Signed("2.0"), &cleared));
        // An update lapses the clearance until the owner looks again.
        assert!(!automatic_ready("signed", &Signed("2.1"), &cleared));
        // Clearing one provider never clears another.
        assert!(!automatic_ready("other", &Signed("2.0"), &cleared));
    }
}
