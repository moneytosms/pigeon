//! Owner-only solo agent watch. Local agents report through opt-in hooks
//! (`pigeon watch hook`); the registry and names live in the private daemon
//! home and are never sent to a room. Hook reports are accepted only over the
//! owner socket, never from the web view.
use pigeon_watch::{Report, Watch, terminal::Terminal};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

type Out<T> = Result<T, String>;

const MAX_STATE: u64 = 8 * 1024 * 1024;
const FLUSH: Duration = Duration::from_secs(5);

static WATCH: Mutex<Option<Watch>> = Mutex::new(None);
static DIRTY: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn path(home: &Path) -> PathBuf {
    home.join("watch.json")
}

fn load(home: &Path) -> Watch {
    let Ok(file) = fs::File::open(path(home)) else {
        return Watch::default();
    };
    let mut bytes = Vec::new();
    if file.take(MAX_STATE + 1).read_to_end(&mut bytes).is_err() || bytes.len() as u64 > MAX_STATE {
        return Watch::default();
    }
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn save(home: &Path, watch: &Watch) -> Out<()> {
    let encoded = serde_json::to_vec(watch).map_err(|_| "watch_unavailable")?;
    if encoded.len() as u64 > MAX_STATE {
        return Err("watch_too_large".into());
    }
    let mut random = [0_u8; 8];
    getrandom::fill(&mut random).map_err(|_| "watch_unavailable")?;
    let staged = path(home).with_extension(format!(
        "{}.tmp",
        random.map(|b| format!("{b:02x}")).join("")
    ));
    let persist = || -> std::io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&staged)?;
        file.write_all(&encoded)?;
        file.sync_all()?;
        fs::rename(&staged, path(home))
    };
    persist().map_err(|_| {
        let _ = fs::remove_file(&staged);
        "watch_unavailable".to_string()
    })
}

fn with<T>(home: &Path, f: impl FnOnce(&mut Watch) -> Out<T>) -> Out<T> {
    let mut guard = WATCH.lock().map_err(|_| "watch_unavailable")?;
    let watch = guard.get_or_insert_with(|| load(home));
    f(watch)
}

/// Flush hook updates every few seconds instead of on every tool call.
pub(crate) fn start(home: PathBuf) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = thread::Builder::new()
        .name("pigeon-watch".into())
        .spawn(move || {
            loop {
                thread::sleep(FLUSH);
                flush(&home);
            }
        });
}

fn flush(home: &Path) {
    if DIRTY.swap(false, Ordering::SeqCst) {
        let saved = WATCH
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|w| save(home, w)));
        if matches!(saved, Some(Err(_))) {
            DIRTY.store(true, Ordering::SeqCst);
        }
    }
}

fn key(req: &Value) -> Out<String> {
    req["key"]
        .as_str()
        .filter(|k| !k.is_empty() && k.len() <= 300 && !k.chars().any(char::is_control))
        .map(str::to_owned)
        .ok_or_else(|| "invalid_key".into())
}

/// The usage provider whose transcripts belong to a watch provider id.
fn usage_provider(provider: &str) -> Option<pigeon_usage::Provider> {
    use pigeon_usage::Provider::*;
    Some(match provider {
        "claude" => Claude,
        "codex" => Codex,
        "opencode" => OpenCode,
        "agy" | "antigravity" => Antigravity,
        _ => return None,
    })
}

type Sessions = std::collections::HashMap<(pigeon_usage::Provider, String), pigeon_usage::Totals>;

/// Add cost and tokens to each top-level agent from local usage, matched by
/// provider and session id. A session's helpers write to the same session, so
/// the total includes them and subagents get none of their own. `usage_on`
/// tells the views whether usage is turned on at all.
fn with_usage(mut view: Value, sessions: Option<&Sessions>) -> Value {
    view["usage_on"] = json!(sessions.is_some());
    let Some(sessions) = sessions else {
        return view;
    };
    if let Some(agents) = view["agents"].as_array_mut() {
        for a in agents.iter_mut().filter(|a| a["parent"].is_null()) {
            let Some(provider) = a["provider"].as_str().and_then(usage_provider) else {
                continue;
            };
            // Usage keeps the first 64 characters of a session id.
            let session: String = a["session"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(64)
                .collect();
            if let Some(t) = sessions.get(&(provider, session)) {
                a["usage"] = json!({
                    "cost": t.cost,
                    "tokens": t.tokens.total(),
                    "output": t.tokens.output,
                    "calls": t.calls,
                    "unpriced": t.unpriced,
                });
            }
        }
    }
    view
}

/// A program only this user or root can change.
fn ours(path: &Path) -> bool {
    let uid = rustix::process::geteuid().as_raw();
    fs::metadata(path).is_ok_and(|m| {
        m.is_file()
            && m.mode() & 0o111 != 0
            && m.mode() & 0o022 == 0
            && (m.uid() == 0 || m.uid() == uid)
    })
}

/// Show the terminal an agent runs in: each pane from the outside in, then
/// the app's window. Only the programs `Terminal` accepts run, with fixed
/// arguments, and only if nobody else can write to them.
fn focus(terminal: &Terminal) -> Out<Value> {
    let run = |cmd: &mut Command| {
        let Ok(mut child) = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        for _ in 0..50 {
            match child.try_wait() {
                Ok(None) => thread::sleep(Duration::from_millis(100)),
                done => return matches!(done, Ok(Some(s)) if s.success()),
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        false
    };
    let mut shown = None;
    for pane in &terminal.panes {
        let Some(bin) = fs::canonicalize(&pane.bin).ok().filter(|p| ours(p)) else {
            continue;
        };
        let mut cmd = Command::new(bin);
        match pane.kind.as_str() {
            "orca" => {
                cmd.args(["terminal", "switch", "--terminal", &pane.id]);
            }
            "herdr" => {
                cmd.args(["agent", "focus", &pane.id]);
                if let Some(s) = &pane.socket {
                    cmd.env("HERDR_SOCKET_PATH", s);
                }
            }
            _ => {
                if let Some(s) = &pane.socket {
                    cmd.args(["-S", s]);
                }
                cmd.args(["switch-client", "-t", &pane.id]);
            }
        }
        if run(&mut cmd) {
            shown = Some(pane.kind.clone());
        }
    }
    if cfg!(target_os = "macos")
        && let Some(app) = &terminal.app
        && run(Command::new("/usr/bin/open").args(["-b", app]))
    {
        shown = shown.or(Some("its app".into()));
    }
    shown
        .map(|s| json!({"shown":s}))
        .ok_or_else(|| "focus_failed".into())
}

pub(crate) fn request(home: &Path, req: &Value) -> Out<Value> {
    match req["op"].as_str().ok_or("invalid")? {
        "watch" => {
            let view = with(home, |w| Ok(w.view(now())))?;
            Ok(with_usage(
                view,
                crate::usage::session_totals(home).as_deref(),
            ))
        }
        "watch_event" => {
            let report = Report::from_request(req)?;
            let directive = with(home, |w| {
                w.ingest(&report, now());
                if report.ask.is_some() {
                    // Its number must not be used again after a crash, so
                    // without a save it can only be answered in the terminal.
                    save(home, w)?;
                }
                Ok(w.directive(&report))
            })?;
            DIRTY.store(true, Ordering::SeqCst);
            let mut reply = json!({"ok":true});
            if report.control
                && let (Value::Object(m), Value::Object(d)) = (&mut reply, directive.to_value())
            {
                m.extend(d);
            }
            Ok(reply)
        }
        // A control-mode hook holding a paused tool, or waiting for the answer
        // to permission prompt `ask`, asks whether to go on.
        "watch_poll" => {
            let provider = req["provider"].as_str().ok_or("invalid_id")?;
            let session = req["session"].as_str().ok_or("invalid_id")?;
            let state = with(home, |w| {
                Ok(match req.get("ask") {
                    None => w.poll(provider, session),
                    Some(id) => {
                        let id = id.as_u64().ok_or("invalid_id")?;
                        w.poll_ask(provider, session, id, req["fingerprint"].as_str(), now())
                    }
                })
            })?;
            if state == "stop" {
                DIRTY.store(true, Ordering::SeqCst);
            }
            Ok(json!({"state":state}))
        }
        "watch_control" => with(home, |w| {
            w.command(&key(req)?, req, now())?;
            save(home, w)?;
            Ok(w.view(now()))
        }),
        // Review an agent's work: files changed in its folder, then one patch.
        // Git runs with the provider evidence guard (no repository config
        // helpers, no hooks, no network), outside the registry lock.
        "watch_changes" | "watch_diff" => {
            let k = key(req)?;
            let root = k.split_once('/').map(|x| x.0).unwrap_or(&k).to_owned();
            let folder = with(home, |w| {
                w.agents
                    .iter()
                    .find(|a| a.key == root)
                    .map(|a| a.folder.clone())
                    .ok_or_else(|| "unknown_agent".to_string())
            })?;
            if !Path::new(&folder).is_absolute() {
                return Err("no_folder".into());
            }
            Ok(if req["op"] == "watch_changes" {
                crate::provider::git::changes(Path::new(&folder))
            } else {
                let file = req["file"]
                    .as_str()
                    .filter(|f| !f.is_empty() && f.len() <= 1024)
                    .ok_or("invalid_file")?;
                crate::provider::git::file_patch(Path::new(&folder), file)
            })
        }
        "watch_peek" => {
            let k = key(req)?;
            let root = k.split_once('/').map(|x| x.0).unwrap_or(&k).to_owned();
            let (transcript, session) = with(home, |w| {
                let a = w
                    .agents
                    .iter()
                    .find(|a| a.key == root)
                    .ok_or("unknown_agent")?;
                match (&a.transcript, a.control) {
                    (Some(t), true) => Ok((t.clone(), a.session.clone())),
                    _ => Err("no_control".to_string()),
                }
            })?;
            // Read outside the lock: the file may be large.
            pigeon_watch::peek::last_reply(Path::new(&transcript), &session)
        }
        "watch_focus" => {
            let k = key(req)?;
            let root = k.split_once('/').map(|x| x.0).unwrap_or(&k).to_owned();
            let terminal = with(home, |w| {
                w.agents
                    .iter()
                    .find(|a| a.key == root)
                    .ok_or("unknown_agent")?
                    .terminal
                    .clone()
                    .ok_or_else(|| "no_terminal".to_string())
            })?;
            focus(&terminal)
        }
        "watch_label" => {
            let target = match req["scope"].as_str() {
                None | Some("agent") => format!("agent:{}", key(req)?),
                Some("folder") => format!("folder:{}", key(req)?),
                _ => return Err("invalid_scope".into()),
            };
            with(home, |w| {
                w.label(&target, req)?;
                save(home, w)?;
                Ok(w.view(now()))
            })
        }
        "watch_forget" => with(home, |w| {
            w.forget(&key(req)?)?;
            save(home, w)?;
            Ok(w.view(now()))
        }),
        _ => Err("unsupported".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_is_added_to_matching_top_level_agents_only() {
        use pigeon_usage::{Provider, Tokens, Totals};
        let view = json!({"agents":[
            {"key":"claude:s1","provider":"claude","session":"s1","parent":null},
            {"key":"claude:s1/a","provider":"claude","session":"s1","parent":"claude:s1"},
            {"key":"codex:t9","provider":"codex","session":"t9","parent":null},
            {"key":"script:j","provider":"script","session":"j","parent":null},
        ]});
        let off = with_usage(view.clone(), None);
        assert_eq!(off["usage_on"], false);
        assert!(off["agents"][0].get("usage").is_none());
        let mut sessions = Sessions::new();
        sessions.insert(
            (Provider::Claude, "s1".into()),
            Totals {
                calls: 3,
                tokens: Tokens {
                    input: 100,
                    output: 50,
                    ..Default::default()
                },
                cost: 0.25,
                unpriced: 0,
            },
        );
        let on = with_usage(view, Some(&sessions));
        assert_eq!(on["usage_on"], true);
        assert_eq!(on["agents"][0]["usage"]["cost"], 0.25);
        assert_eq!(on["agents"][0]["usage"]["tokens"], 150);
        assert_eq!(on["agents"][0]["usage"]["calls"], 3);
        // Helpers are counted in their session, not twice.
        assert!(on["agents"][1].get("usage").is_none());
        // No transcript for this Codex thread, and scripts have none at all.
        assert!(on["agents"][2].get("usage").is_none());
        assert!(on["agents"][3].get("usage").is_none());
    }

    #[test]
    fn events_labels_and_private_file() {
        let home = tempfile::tempdir().unwrap();
        // The registry is process-wide; reset it for this test.
        *WATCH.lock().unwrap() = None;
        let h = home.path();
        let ev = json!({"op":"watch_event","provider":"claude","session":"s1","event":"tool","tool":"Read","folder":"/w"});
        request(h, &ev).unwrap();
        let view = request(h, &json!({"op":"watch"})).unwrap();
        assert_eq!(view["agents"][0]["state"], "working");
        let named = request(
            h,
            &json!({"op":"watch_label","key":"claude:s1","name":"Reader","sprite":"owl"}),
        )
        .unwrap();
        assert_eq!(named["agents"][0]["name"], "Reader");
        let mode = fs::metadata(path(h)).unwrap().mode();
        assert_eq!(mode & 0o777, 0o600);
        // A restart keeps names.
        *WATCH.lock().unwrap() = None;
        let view = request(h, &json!({"op":"watch"})).unwrap();
        assert_eq!(view["agents"][0]["name"], "Reader");
        assert!(
            request(
                h,
                &json!({"op":"watch_label","key":"claude:s1","scope":"room"})
            )
            .is_err()
        );
        assert!(
            request(
                h,
                &json!({"op":"watch_event","provider":"claude","session":"a b"})
            )
            .is_err()
        );
        request(h, &json!({"op":"watch_forget","key":"claude:s1"})).unwrap();
        let view = request(h, &json!({"op":"watch"})).unwrap();
        assert_eq!(view["agents"].as_array().unwrap().len(), 0);

        // Control mode: a plain report gets no directive and refuses control.
        let plain = request(h, &ev).unwrap();
        assert_eq!(plain, json!({"ok":true}));
        let pause = json!({"op":"watch_control","key":"claude:s1","action":"pause"});
        assert_eq!(request(h, &pause).unwrap_err(), "no_control");
        assert_eq!(
            request(h, &json!({"op":"watch_peek","key":"claude:s1"})).unwrap_err(),
            "no_control"
        );
        let mut ctl = ev.clone();
        ctl["control"] = json!(true);
        ctl["hook"] = json!("PreToolUse");
        ctl["transcript"] = json!("/nowhere/projects/p/s1.jsonl");
        assert_eq!(request(h, &ctl).unwrap()["directive"], "none");
        request(h, &pause).unwrap();
        assert_eq!(request(h, &ctl).unwrap()["directive"], "hold");
        let poll = json!({"op":"watch_poll","provider":"claude","session":"s1"});
        assert_eq!(request(h, &poll).unwrap()["state"], "hold");
        request(
            h,
            &json!({"op":"watch_control","key":"claude:s1","action":"stop"}),
        )
        .unwrap();
        assert_eq!(request(h, &poll).unwrap()["state"], "stop");
        assert_eq!(request(h, &poll).unwrap()["state"], "go");
        // Peek reads only a real transcript of this session.
        assert_eq!(
            request(h, &json!({"op":"watch_peek","key":"claude:s1"})).unwrap_err(),
            "no_transcript"
        );
        *WATCH.lock().unwrap() = None;
    }
}
