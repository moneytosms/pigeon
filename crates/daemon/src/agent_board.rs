//! Agent-built board (#77), owner opt-in. The owner's own provider designs a
//! declarative view spec from a bounded board summary, and Pigeon renders it.
//!
//! This is the one exception to SPEC section 9's "no idle model polling":
//! off by default, a schedule the owner picks and can see, a quota estimate
//! the owner accepts before it starts, skipped when the board has not
//! changed, held by the global pause, and one switch to turn it off. A timed
//! run only uses a provider that is cleared for unattended use; otherwise it
//! waits for the owner to run it.
use crate::board::{read_private, snapshot, write_private};
use pigeon_board::agent::{self, Spec};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

type Out<T> = Result<T, String>;

/// Minutes between timed runs the owner can pick.
pub const EVERY: [u64; 6] = [20, 30, 60, 120, 240, 480];
const DEFAULT_EVERY: u64 = 60;
const MAX_RUNS: usize = 50;
const MAX_FAILURES: u32 = 3;
const TICK: Duration = Duration::from_secs(60);
const SENDS: &str = "Goal names, lane names, item titles, states and labels from your board, plus what you asked for. No links, file paths or assignees.";

static EDIT: Mutex<()> = Mutex::new(());
static RUN: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Run {
    at: u64,
    trigger: String,
    outcome: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    provider: Option<String>,
    #[serde(default)]
    repeat: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    every: u64,
    #[serde(default)]
    instruction: String,
    #[serde(default)]
    spec: Option<Spec>,
    #[serde(default)]
    spec_at: Option<u64>,
    #[serde(default)]
    fingerprint: Option<String>,
    #[serde(default)]
    next_at: Option<u64>,
    #[serde(default)]
    pending: bool,
    #[serde(default)]
    failures: u32,
    #[serde(default)]
    paused: Option<String>,
    #[serde(default)]
    runs: Vec<Run>,
    /// The owner's own switch for timed runs without them (#95). Only counts
    /// while the provider is also cleared for unattended use.
    #[serde(default)]
    unattended: bool,
}

impl Saved {
    fn every(&self) -> u64 {
        if EVERY.contains(&self.every) {
            self.every
        } else {
            DEFAULT_EVERY
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn path(home: &Path) -> PathBuf {
    home.join("agent-board.json")
}

/// Most timed runs a day at this schedule. Skipped runs make it fewer.
pub fn runs_per_day(every: u64) -> u64 {
    1440 / every.max(1)
}

fn edit<T>(home: &Path, apply: impl FnOnce(&mut Saved) -> Out<T>) -> Out<T> {
    let _guard = EDIT.lock().map_err(|_| "agent_board_unavailable")?;
    let mut saved: Saved = read_private(&path(home));
    let out = apply(&mut saved)?;
    write_private(&path(home), &saved)?;
    Ok(out)
}

/// Repeated "unchanged" or "waiting" results fold into one row.
fn record(saved: &mut Saved, run: Run) {
    if let Some(last) = saved.runs.last_mut()
        && last.trigger == run.trigger
        && last.outcome == run.outcome
        && last.provider == run.provider
        && matches!(run.outcome.as_str(), "unchanged" | "needs_owner" | "paused")
    {
        last.at = run.at;
        last.repeat = last.repeat.saturating_add(1);
        return;
    }
    saved.runs.push(run);
    if saved.runs.len() > MAX_RUNS {
        let extra = saved.runs.len() - MAX_RUNS;
        saved.runs.drain(..extra);
    }
}

/// A private, empty folder the provider runs in. Never a project folder.
fn workdir(home: &Path) -> Out<PathBuf> {
    let dir = home.join("agent-board-work");
    match fs::symlink_metadata(&dir) {
        Ok(m) if m.is_dir() && m.mode() & 0o077 == 0 => {}
        Ok(_) => return Err("agent_board_unavailable".into()),
        Err(_) => fs::DirBuilder::new()
            .mode(0o700)
            .create(&dir)
            .map_err(|_| "agent_board_unavailable")?,
    }
    if fs::read_dir(&dir)
        .map_err(|_| "agent_board_unavailable")?
        .next()
        .is_some()
    {
        return Err("agent_board_unavailable".into());
    }
    Ok(dir)
}

fn outcome(trigger: &str, outcome: &str, provider: Option<&str>) -> Run {
    Run {
        at: now(),
        trigger: trigger.into(),
        outcome: outcome.into(),
        provider: provider.map(str::to_owned),
        repeat: 0,
    }
}

/// One refresh. `owner` runs come from the owner pressing Run now; `timer`
/// runs come from the schedule and never wait on an approval-only provider.
/// Whether a timed run may ask `provider` with nobody there. Both owner
/// switches must be on: the board's own unattended refresh, and the autonomy
/// clearance for this provider at its installed version (`pigeon autonomy
/// provider`). Either one off leaves timed runs waiting for the owner.
pub(crate) fn may_run_unattended(home: &Path, provider: &str) -> bool {
    let saved: Saved = read_private(&path(home));
    saved.unattended && provider_cleared(home, provider)
}

fn provider_cleared(home: &Path, provider: &str) -> bool {
    crate::provider::automatic_provider_ready(provider, &crate::asks::cleared(home))
}

fn run_once(home: &Path, trigger: &str, force: bool) -> Out<Value> {
    let _running = match RUN.try_lock() {
        Ok(g) => g,
        Err(_) => return Err("busy".into()),
    };
    let saved: Saved = read_private(&path(home));
    let provider = saved.provider.clone().ok_or("no_provider")?;
    if trigger == "timer" && crate::asks::paused(home) {
        edit(home, |s| {
            record(s, outcome(trigger, "paused", Some(&provider)));
            Ok(())
        })?;
        return Ok(json!({"outcome":"paused"}));
    }
    let (board, lanes) = snapshot(home, true)?;
    let fp = agent::fingerprint(&board.goals, &lanes);
    if !force && saved.spec.is_some() && saved.fingerprint.as_deref() == Some(fp.as_str()) {
        edit(home, |s| {
            if trigger == "owner" {
                s.pending = false;
            }
            record(s, outcome(trigger, "unchanged", Some(&provider)));
            Ok(())
        })?;
        return Ok(json!({"outcome":"unchanged"}));
    }
    if trigger == "timer" && !may_run_unattended(home, &provider) {
        edit(home, |s| {
            s.pending = true;
            record(s, outcome(trigger, "needs_owner", Some(&provider)));
            Ok(())
        })?;
        return Ok(json!({"outcome":"needs_owner"}));
    }
    let question = agent::prompt(&saved.instruction, &agent::summary(&board.goals, &lanes));
    let answer = workdir(home).and_then(|dir| {
        crate::provider::request(&json!({
            "op": "board",
            "provider": provider,
            "project": dir,
            "question": question,
        }))
    });
    let spec = answer
        .and_then(|a| agent::parse_spec(a["answer"].as_str().unwrap_or("")).map_err(str::to_owned));
    match spec {
        Ok(spec) => {
            // Notes may become a team summary; rooms set to "ask" hold them for approval.
            crate::team_board::propose(home, &spec.notes);
            edit(home, |s| {
                s.spec = Some(spec);
                s.spec_at = Some(now());
                s.fingerprint = Some(fp);
                s.failures = 0;
                s.pending = false;
                s.paused = None;
                record(s, outcome(trigger, "updated", Some(&provider)));
                Ok(json!({"outcome":"updated"}))
            })
        }
        Err(error) => {
            let code = failure_code(&error);
            edit(home, |s| {
                s.failures = s.failures.saturating_add(1);
                if s.enabled && s.failures >= MAX_FAILURES {
                    s.enabled = false;
                    s.next_at = None;
                    s.paused = Some("failed_3_times".into());
                }
                record(
                    s,
                    outcome(trigger, &format!("failed:{code}"), Some(&provider)),
                );
                Ok(())
            })?;
            Err(code.into())
        }
    }
}

/// The reason kept for a failed run. Only these codes are stored; a provider's
/// own error text never is.
fn failure_code(error: &str) -> &'static str {
    match error {
        "busy" => "busy",
        "cancelled" => "cancelled",
        "invalid_answer" => "invalid_answer",
        "invalid_spec" => "invalid_spec",
        "agent_board_unavailable" => "agent_board_unavailable",
        "provider_unavailable" => "provider_unavailable",
        "codex_auth_file_missing" => "provider_unavailable",
        _ => "provider_failed",
    }
}

fn view(home: &Path) -> Out<Value> {
    let saved: Saved = read_private(&path(home));
    let (board, lanes) = snapshot(home, false)?;
    let every = saved.every();
    Ok(json!({
        "enabled": saved.enabled,
        "provider": saved.provider,
        "every": every,
        "every_options": EVERY,
        "runs_per_day": runs_per_day(every),
        "instruction": saved.instruction,
        "unattended": saved
            .provider
            .as_deref()
            .map(|p| saved.unattended && provider_cleared(home, p)),
        "unattended_on": saved.unattended,
        "provider_cleared": saved
            .provider
            .as_deref()
            .map(|p| provider_cleared(home, p)),
        "sends": SENDS,
        "pending": saved.pending,
        "paused": saved.paused,
        "next_at": saved.next_at.filter(|_| saved.enabled),
        "spec_at": saved.spec_at,
        "changed": saved.spec.is_some()
            && saved.fingerprint.as_deref()
                != Some(agent::fingerprint(&board.goals, &lanes).as_str()),
        "board": saved
            .spec
            .as_ref()
            .map(|spec| agent::render(spec, &board.goals, &lanes, now())),
        "runs": saved.runs.iter().rev().take(10).collect::<Vec<_>>(),
    }))
}

fn set(home: &Path, req: &Value) -> Out<Value> {
    let every = match req.get("every") {
        None => None,
        Some(v) => Some(
            v.as_u64()
                .filter(|n| EVERY.contains(n))
                .ok_or("invalid_every")?,
        ),
    };
    let provider = match req.get("provider") {
        None => None,
        Some(v) => {
            let id = v.as_str().ok_or("invalid_provider")?;
            crate::provider::get(id)?;
            Some(id.to_owned())
        }
    };
    let instruction = match req.get("instruction") {
        None => None,
        Some(v) => {
            let text = v.as_str().ok_or("invalid_instruction")?;
            if text.contains('\0') || text.chars().count() > agent::MAX_INSTRUCTION {
                return Err("invalid_instruction".into());
            }
            Some(if text.trim().is_empty() {
                String::new()
            } else {
                pigeon_board::clean(text, agent::MAX_INSTRUCTION)
            })
        }
    };
    let enabled = match req.get("enabled") {
        None => None,
        Some(v) => Some(v.as_bool().ok_or("invalid")?),
    };
    let unattended = match req.get("unattended") {
        None => None,
        Some(v) => Some(v.as_bool().ok_or("invalid")?),
    };
    let accept = req.get("accept").map(|v| v.as_u64().unwrap_or(0));
    edit(home, |s| {
        if let Some(p) = provider {
            // A different provider needs the owner to opt in again.
            if s.provider.as_deref() != Some(p.as_str()) {
                s.unattended = false;
            }
            s.provider = Some(p);
        }
        if let Some(i) = instruction {
            s.instruction = i;
        }
        let schedule_changed = every.is_some_and(|e| e != s.every());
        if let Some(e) = every {
            s.every = e;
        }
        match enabled {
            Some(false) => {
                s.enabled = false;
                s.next_at = None;
                s.pending = false;
            }
            Some(true) => {
                if s.provider.is_none() {
                    return Err("no_provider".into());
                }
                if accept != Some(runs_per_day(s.every())) {
                    return Err("confirm_quota".into());
                }
                if !s.enabled {
                    s.failures = 0;
                    s.paused = None;
                }
                s.enabled = true;
                s.next_at = Some(now() + 60);
            }
            None if s.enabled && schedule_changed => {
                if accept != Some(runs_per_day(s.every())) {
                    return Err("confirm_quota".into());
                }
                s.next_at = Some(now() + s.every() * 60);
            }
            None => {}
        }
        match unattended {
            Some(false) => s.unattended = false,
            Some(true) => {
                if s.provider.is_none() {
                    return Err("no_provider".into());
                }
                // Same confirmation as the schedule: the owner sees the most
                // runs a day it can make without them.
                if accept != Some(runs_per_day(s.every())) {
                    return Err("confirm_quota".into());
                }
                s.unattended = true;
            }
            None => {}
        }
        Ok(())
    })?;
    view(home)
}

pub(crate) fn request(home: &Path, req: &Value) -> Out<Value> {
    match req["op"].as_str() {
        Some("agent_board") => view(home),
        Some("agent_board_set") => set(home, req),
        Some("agent_board_run") => {
            let force = req.get("force").and_then(Value::as_bool).unwrap_or(false);
            let result = run_once(home, "owner", force)?;
            let mut v = view(home)?;
            v["outcome"] = result["outcome"].clone();
            Ok(v)
        }
        _ => Err("invalid".into()),
    }
}

/// Starts the schedule. It only does anything once the owner turns it on.
pub fn start(home: PathBuf) {
    let _ = thread::Builder::new()
        .name("agent-board".into())
        .spawn(move || {
            loop {
                thread::sleep(TICK);
                let due = edit(&home, |s| {
                    let t = now();
                    if s.enabled && s.next_at.is_some_and(|n| n <= t) {
                        s.next_at = Some(t + s.every() * 60);
                        Ok(true)
                    } else {
                        Ok(false)
                    }
                });
                if due == Ok(true) {
                    let _ = run_once(&home, "timer", false);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(
            dir.path(),
            std::os::unix::fs::PermissionsExt::from_mode(0o700),
        )
        .unwrap();
        dir
    }

    #[test]
    fn turning_on_needs_a_provider_and_the_quota_estimate() {
        let h = home();
        let v = request(h.path(), &json!({"op":"agent_board"})).unwrap();
        assert_eq!(v["enabled"], false);
        assert_eq!(v["every"], 60);
        assert_eq!(v["runs_per_day"], 24);
        assert_eq!(
            set(h.path(), &json!({"enabled":true,"accept":24})).unwrap_err(),
            "no_provider"
        );
        assert_eq!(
            set(h.path(), &json!({"provider":"nope"})).unwrap_err(),
            "provider_unavailable"
        );
        assert_eq!(
            set(h.path(), &json!({"every":7})).unwrap_err(),
            "invalid_every"
        );
        let v = set(h.path(), &json!({"provider":"claude","every":20})).unwrap();
        assert_eq!(v["runs_per_day"], 72);
        assert_eq!(v["unattended"], false);
        assert_eq!(
            set(h.path(), &json!({"enabled":true,"accept":24})).unwrap_err(),
            "confirm_quota"
        );
        let v = set(h.path(), &json!({"enabled":true,"accept":72})).unwrap();
        assert_eq!(v["enabled"], true);
        assert!(v["next_at"].as_u64().is_some());
        // A new schedule while on needs a new estimate; turning off never does.
        assert_eq!(
            set(h.path(), &json!({"every":30})).unwrap_err(),
            "confirm_quota"
        );
        let v = set(h.path(), &json!({"enabled":false})).unwrap();
        assert_eq!(v["enabled"], false);
        assert!(v["next_at"].is_null());
    }

    #[test]
    fn timed_runs_skip_and_wait_without_calling_a_model() {
        let h = home();
        set(h.path(), &json!({"provider":"claude"})).unwrap();
        // Claude is approval-only, so a timed run waits for the owner.
        let r = run_once(h.path(), "timer", false).unwrap();
        assert_eq!(r["outcome"], "needs_owner");
        let r = run_once(h.path(), "timer", false).unwrap();
        assert_eq!(r["outcome"], "needs_owner");
        let v = view(h.path()).unwrap();
        assert_eq!(v["pending"], true);
        assert_eq!(v["runs"].as_array().unwrap().len(), 1);
        assert_eq!(v["runs"][0]["repeat"], 1);
        // With a spec for this exact board, nothing has changed to redo.
        edit(h.path(), |s| {
            let (b, l) = snapshot(h.path(), false)?;
            s.fingerprint = Some(agent::fingerprint(&b.goals, &l));
            s.spec = Some(agent::parse_spec(r#"{"title":"T","lanes":[{"name":"All"}]}"#).unwrap());
            Ok(())
        })
        .unwrap();
        let r = run_once(h.path(), "owner", false).unwrap();
        assert_eq!(r["outcome"], "unchanged");
        let v = view(h.path()).unwrap();
        assert_eq!(v["pending"], false);
        assert_eq!(v["changed"], false);
        assert_eq!(v["board"]["lanes"][0]["name"], "All");
    }

    #[test]
    fn unattended_refresh_needs_both_owner_switches() {
        let h = home();
        assert_eq!(
            set(h.path(), &json!({"unattended":true,"accept":24})).unwrap_err(),
            "no_provider"
        );
        set(h.path(), &json!({"provider":"claude","every":30})).unwrap();
        // The board's own switch shows the run count first.
        assert_eq!(
            set(h.path(), &json!({"unattended":true})).unwrap_err(),
            "confirm_quota"
        );
        let v = set(h.path(), &json!({"unattended":true,"accept":48})).unwrap();
        assert_eq!(v["unattended_on"], true);
        // Claude is not cleared in autonomy here, so nothing runs without the owner.
        assert_eq!(v["provider_cleared"], false);
        assert_eq!(v["unattended"], false);
        assert!(!may_run_unattended(h.path(), "claude"));
        // Another provider needs a fresh opt-in.
        let v = set(h.path(), &json!({"provider":"codex"})).unwrap();
        assert_eq!(v["unattended_on"], false);
        let v = set(h.path(), &json!({"unattended":false})).unwrap();
        assert_eq!(v["unattended_on"], false);
    }

    #[test]
    fn board_run_with_fake_provider_in_empty_folder_succeeds() {
        // The fake provider is listed only when PIGEON_TEST_PROVIDER=1; set it
        // in a child process so parallel tests never see it.
        if std::env::var_os("PIGEON_FIXTURE_SUBPROCESS").is_none() {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "agent_board::tests::board_run_with_fake_provider_in_empty_folder_succeeds",
                ])
                .env("PIGEON_FIXTURE_SUBPROCESS", "1")
                .env("PIGEON_TEST_PROVIDER", "1")
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{} {}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            );
            assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
            return;
        }
        let h = home();
        set(h.path(), &json!({"provider":"fake"})).unwrap();
        let r = run_once(h.path(), "owner", true).unwrap();
        assert_eq!(r["outcome"], "updated");
        let v = view(h.path()).unwrap();
        assert_eq!(v["runs"][0]["outcome"], "updated");
    }

    #[test]
    fn stored_failure_codes_are_fixed() {
        assert_eq!(failure_code("invalid_spec"), "invalid_spec");
        assert_eq!(failure_code("busy"), "busy");
        // Provider text, including the old evidence error, is never kept.
        assert_eq!(
            failure_code("no project evidence available"),
            "provider_failed"
        );
        assert_eq!(failure_code("provider timed out"), "provider_failed");
    }

    #[test]
    fn run_folder_is_private_and_empty() {
        let h = home();
        let dir = workdir(h.path()).unwrap();
        assert_eq!(fs::metadata(&dir).unwrap().mode() & 0o777, 0o700);
        fs::write(dir.join("planted"), "x").unwrap();
        assert!(workdir(h.path()).is_err());
    }
}
