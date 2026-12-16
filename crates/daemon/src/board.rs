//! Owner-only roadmap board (#74). The definition and the last fetch live in
//! the private daemon home. GitHub is read with the owner's own `gh` login,
//! read only, from a fixed argv; nothing here is sent to a room.
use pigeon_board::{
    Board, Goal, Guess, Lane, ListItem, MAX_GOALS, MAX_LIST_ITEMS, MAX_NAME, MAX_TEXT, Source,
    State, activity, check_goal, clean, file, github, kanban, list_lane, metrics, progress,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

type Out<T> = Result<T, String>;

/// GitHub is rechecked when a view asks and the last fetch is older than this.
pub const STALE_SECS: u64 = 300;
const REFRESH_BUDGET: Duration = Duration::from_secs(30);
const CALL_LIMIT: Duration = Duration::from_secs(15);
const MAX_GH_OUTPUT: u64 = 8 * 1024 * 1024;
const MAX_STATE: u64 = 4 * 1024 * 1024;
const KANBAN_CAP: usize = 50;
const ACTIVITY: usize = 30;
const MAX_GUESS: usize = 80;

static REFRESH: Mutex<()> = Mutex::new(());
static RUNNING: AtomicBool = AtomicBool::new(false);
static EDIT: Mutex<()> = Mutex::new(());

#[derive(Default, Serialize, Deserialize)]
struct Cache {
    fetched_at: Option<u64>,
    lanes: Vec<Lane>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn read_private<T: for<'a> Deserialize<'a> + Default>(path: &Path) -> T {
    let Ok(file) = fs::File::open(path) else {
        return T::default();
    };
    let mut bytes = Vec::new();
    if file.take(MAX_STATE + 1).read_to_end(&mut bytes).is_err() || bytes.len() as u64 > MAX_STATE {
        return T::default();
    }
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub(crate) fn write_private<T: Serialize>(path: &Path, value: &T) -> Out<()> {
    let encoded = serde_json::to_vec(value).map_err(|_| "board_unavailable")?;
    if encoded.len() as u64 > MAX_STATE {
        return Err("board_too_large".into());
    }
    let mut random = [0_u8; 8];
    getrandom::fill(&mut random).map_err(|_| "board_unavailable")?;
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
        file.write_all(&encoded)?;
        file.sync_all()?;
        fs::rename(&staged, path)
    };
    persist().map_err(|_| {
        let _ = fs::remove_file(&staged);
        "board_unavailable".to_string()
    })
}

fn board_path(home: &Path) -> PathBuf {
    home.join("board.json")
}
fn cache_path(home: &Path) -> PathBuf {
    home.join("board-cache.json")
}

fn new_id() -> Out<String> {
    let mut random = [0_u8; 8];
    getrandom::fill(&mut random).map_err(|_| "board_unavailable")?;
    Ok(random.map(|b| format!("{b:02x}")).join(""))
}

/// `gh` from PATH or a usual install location. The binary must be a regular,
/// executable file that the owner or root owns and nobody else can write.
fn find_gh() -> Option<PathBuf> {
    let from_path = env::var_os("PATH")
        .map(|p| env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default();
    let fixed = [
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/usr/bin",
        "/home/linuxbrew/.linuxbrew/bin",
    ]
    .map(PathBuf::from);
    let uid = rustix::process::geteuid().as_raw();
    from_path
        .into_iter()
        .chain(fixed)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("gh"))
        .filter_map(|p| fs::canonicalize(p).ok())
        .find(|p| {
            fs::metadata(p).is_ok_and(|m| {
                m.is_file()
                    && m.permissions().mode() & 0o111 != 0
                    && m.permissions().mode() & 0o022 == 0
                    && (m.uid() == 0 || m.uid() == uid)
            })
        })
}

struct GhCli {
    exe: PathBuf,
    deadline: Instant,
}

impl github::Gh for GhCli {
    fn api(&mut self, args: &[String]) -> Result<Value, String> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("github_timeout".into());
        }
        let limit = left.min(CALL_LIMIT);
        let mut child = Command::new(&self.exe)
            .arg("api")
            .args(args)
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("GH_PAGER", "")
            .env("NO_COLOR", "1")
            .env_remove("GH_DEBUG")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| "github_cli_missing")?;
        let mut stdout = child.stdout.take().ok_or("github_failed")?;
        let mut stderr = child.stderr.take().ok_or("github_failed")?;
        let out = thread::spawn(move || {
            let mut b = Vec::new();
            let _ = (&mut stdout).take(MAX_GH_OUTPUT + 1).read_to_end(&mut b);
            b
        });
        let err = thread::spawn(move || {
            let mut b = Vec::new();
            let _ = (&mut stderr).take(16 * 1024).read_to_end(&mut b);
            b
        });
        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break Some(s),
                Ok(None) if started.elapsed() < limit => thread::sleep(Duration::from_millis(25)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
            }
        };
        let out = out.join().unwrap_or_default();
        let err = err.join().unwrap_or_default();
        match status {
            None => Err("github_timeout".into()),
            Some(s) if !s.success() => Err(github::reason(&String::from_utf8_lossy(&err)).into()),
            Some(_) if out.len() as u64 > MAX_GH_OUTPUT => Err("github_too_large".into()),
            Some(_) => serde_json::from_slice(&out).map_err(|_| "github_failed".into()),
        }
    }
}

fn file_lanes(goal: &Goal, path: &str) -> Vec<Lane> {
    let note = |e: &str| {
        vec![Lane {
            goal: goal.id.clone(),
            name: goal.name.clone(),
            items: vec![],
            error: Some(e.into()),
            prs_open: None,
        }]
    };
    let Ok(f) = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    else {
        return note("file_unavailable");
    };
    match f.metadata() {
        Ok(m) if m.is_file() && m.len() <= file::MAX_FILE => (),
        Ok(m) if m.is_file() => return note("file_too_large"),
        _ => return note("file_unavailable"),
    }
    let mut text = String::new();
    if f.take(file::MAX_FILE).read_to_string(&mut text).is_err() {
        return note("file_unreadable");
    }
    let lanes = file::lanes(&goal.id, &goal.name, &text);
    if lanes.is_empty() {
        note("file_has_no_tasks")
    } else {
        lanes
    }
}

/// Fetch every goal that needs a fetch. Holds the refresh lock, so a second
/// caller waits and then reads the fresh cache.
fn refresh(home: &Path) -> Out<Cache> {
    let _guard = REFRESH.lock().map_err(|_| "board_unavailable")?;
    let board: Board = read_private(&board_path(home));
    let deadline = Instant::now() + REFRESH_BUDGET;
    let mut gh = find_gh().map(|exe| GhCli { exe, deadline });
    let mut lanes = Vec::new();
    for goal in &board.goals {
        match &goal.source {
            Source::List { .. } => (),
            Source::File { path } => lanes.extend(file_lanes(goal, path)),
            _ => match gh.as_mut() {
                Some(gh) => lanes.extend(github::fetch(gh, goal)),
                None => lanes.push(Lane {
                    goal: goal.id.clone(),
                    name: goal.name.clone(),
                    items: vec![],
                    error: Some("github_cli_missing".into()),
                    prs_open: None,
                }),
            },
        }
    }
    let cache = Cache {
        fetched_at: Some(now()),
        lanes,
    };
    write_private(&cache_path(home), &cache)?;
    Ok(cache)
}

fn refresh_in_background(home: &Path) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let home = home.to_owned();
    let spawned = thread::Builder::new().spawn(move || {
        let _ = refresh(&home);
        RUNNING.store(false, Ordering::SeqCst);
    });
    if spawned.is_err() {
        RUNNING.store(false, Ordering::SeqCst);
    }
}

fn summary(goal: &Goal) -> Value {
    let mut v = serde_json::to_value(goal).unwrap_or(Value::Null);
    if let Source::List { items } = &goal.source {
        v["items"] = json!(items.len());
    }
    v
}

/// What each lane shows, with every metric worked out so a view can switch
/// without another request.
fn lane_metrics(board: &Board, lanes: &[Lane]) -> Vec<Value> {
    let at = now();
    lanes
        .iter()
        .map(|lane| {
            let goal = board.goals.iter().find(|g| g.id == lane.goal);
            let show: Vec<&str> = match goal.map(|g| g.metrics.as_slice()) {
                Some(m) if !m.is_empty() => m.iter().map(|m| m.name()).collect(),
                _ => metrics::DEFAULT.iter().map(|m| m.name()).collect(),
            };
            let mut v = metrics::lane(lane, at);
            v["goal"] = json!(lane.goal);
            v["name"] = json!(lane.name);
            v["show"] = json!(show);
            v["guess"] = json!(goal.and_then(|g| g.guess.as_ref()));
            v
        })
        .collect()
}

/// The goals' lanes as a view shows them: kept lists, then the last fetch.
fn lanes_for(board: &Board, cache: &Cache) -> Vec<Lane> {
    let mut lanes = Vec::new();
    for goal in &board.goals {
        if let Some(lane) = list_lane(goal) {
            lanes.push(lane);
            continue;
        }
        let fetched: Vec<&Lane> = cache.lanes.iter().filter(|l| l.goal == goal.id).collect();
        if fetched.is_empty() {
            lanes.push(Lane {
                goal: goal.id.clone(),
                name: goal.name.clone(),
                items: vec![],
                error: Some("not_checked_yet".into()),
                prs_open: None,
            });
        } else {
            lanes.extend(fetched.into_iter().map(|l| Lane {
                name: if l.name.is_empty() {
                    goal.name.clone()
                } else {
                    l.name.clone()
                },
                ..l.clone()
            }));
        }
    }
    lanes
}

/// The board and its lanes for the agent board. With `fetch`, rechecks a
/// stale board first (no model calls, read-only `gh`).
pub(crate) fn snapshot(home: &Path, fetch: bool) -> Out<(Board, Vec<Lane>)> {
    let board: Board = read_private(&board_path(home));
    let mut cache: Cache = read_private(&cache_path(home));
    let needs_fetch = board
        .goals
        .iter()
        .any(|g| !matches!(g.source, Source::List { .. }));
    if fetch
        && needs_fetch
        && cache
            .fetched_at
            .is_none_or(|t| now().saturating_sub(t) >= STALE_SECS)
    {
        cache = refresh(home)?;
    }
    let lanes = lanes_for(&board, &cache);
    Ok((board, lanes))
}

/// Every view at once: the panel switches views without another request.
fn view(board: &Board, cache: &Cache) -> Value {
    let lanes = lanes_for(board, cache);
    json!({
        "goals": board.goals.iter().map(summary).collect::<Vec<_>>(),
        "lanes": lanes,
        "progress": progress(&lanes),
        "kanban": kanban(&lanes, KANBAN_CAP),
        "activity": activity(&lanes, ACTIVITY),
        "metrics": lane_metrics(board, &lanes),
        "fetched_at": cache.fetched_at,
        "refreshing": RUNNING.load(Ordering::SeqCst),
        "stale_after": STALE_SECS,
    })
}

fn text(req: &Value, key: &str, max: usize) -> Out<String> {
    req[key]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= max)
        .map(str::to_owned)
        .ok_or_else(|| format!("invalid_{key}"))
}

fn goal_from(req: &Value) -> Out<Goal> {
    let source = match req["source"].as_str() {
        Some("milestone") => Source::Milestone {
            repo: text(req, "repo", 140)?,
            milestone: text(req, "milestone", 255)?,
        },
        Some("label") => Source::Label {
            repo: text(req, "repo", 140)?,
            label: text(req, "label", 50)?,
        },
        Some("repo") => Source::Repo {
            repo: text(req, "repo", 140)?,
        },
        Some("project") => Source::Project {
            owner: text(req, "owner", 39)?,
            number: text(req, "number", 10)?
                .parse()
                .map_err(|_| "invalid_number")?,
        },
        Some("file") => {
            let raw = text(req, "path", 4096)?;
            let path = fs::canonicalize(&raw).map_err(|_| "file_unavailable")?;
            let ok_ext = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                matches!(e.to_ascii_lowercase().as_str(), "md" | "markdown" | "txt")
            });
            if !ok_ext || !path.is_file() {
                return Err("file_must_be_markdown".into());
            }
            Source::File {
                path: path.to_str().ok_or("invalid_path")?.to_owned(),
            }
        }
        Some("list") => Source::List { items: vec![] },
        _ => return Err("invalid_source".into()),
    };
    let default = match &source {
        Source::Milestone { milestone, .. } => milestone.clone(),
        Source::Label { label, .. } => format!("Label: {label}"),
        Source::Repo { repo } => repo.clone(),
        Source::Project { owner, number } => format!("{owner} project {number}"),
        Source::File { path } => Path::new(path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Roadmap")
            .to_owned(),
        Source::List { .. } => "My list".into(),
    };
    let name = match req.get("name") {
        None => clean(&default, MAX_NAME),
        Some(_) => text(req, "name", MAX_NAME)?,
    };
    let goal = Goal {
        id: new_id()?,
        name,
        source,
        metrics: vec![],
        guess: None,
    };
    check_goal(&goal)?;
    Ok(goal)
}

fn edit<T>(home: &Path, apply: impl FnOnce(&mut Board) -> Out<T>) -> Out<T> {
    let _guard = EDIT.lock().map_err(|_| "board_unavailable")?;
    let mut board: Board = read_private(&board_path(home));
    let result = apply(&mut board)?;
    write_private(&board_path(home), &board)?;
    Ok(result)
}

fn list_items<'a>(board: &'a mut Board, goal: &str) -> Out<&'a mut Vec<ListItem>> {
    match board
        .goals
        .iter_mut()
        .find(|g| g.id == goal)
        .map(|g| &mut g.source)
    {
        Some(Source::List { items }) => Ok(items),
        Some(_) => Err("not_a_list".into()),
        None => Err("goal_not_found".into()),
    }
}

pub(crate) fn request(home: &Path, req: &Value) -> Out<Value> {
    let read = |home: &Path| -> (Board, Cache) {
        (
            read_private(&board_path(home)),
            read_private(&cache_path(home)),
        )
    };
    match req["op"].as_str() {
        Some("board") => {
            let (board, cache) = read(home);
            let needs_fetch = board
                .goals
                .iter()
                .any(|g| !matches!(g.source, Source::List { .. }));
            if needs_fetch
                && cache
                    .fetched_at
                    .is_none_or(|t| now().saturating_sub(t) >= STALE_SECS)
            {
                refresh_in_background(home);
            }
            Ok(view(&board, &cache))
        }
        Some("board_refresh") => {
            let cache = refresh(home)?;
            Ok(view(&read_private(&board_path(home)), &cache))
        }
        Some("board_add") => {
            let goal = goal_from(req)?;
            let fetch = !matches!(goal.source, Source::List { .. });
            let id = goal.id.clone();
            edit(home, |b| {
                if b.goals.len() >= MAX_GOALS {
                    return Err("too_many_goals".into());
                }
                if b.goals
                    .iter()
                    .any(|g| g.source == goal.source && !matches!(g.source, Source::List { .. }))
                {
                    return Err("goal_exists".into());
                }
                b.goals.push(goal);
                Ok(())
            })?;
            if fetch {
                refresh_in_background(home);
            }
            let (board, cache) = read(home);
            let mut v = view(&board, &cache);
            v["added"] = json!(id);
            Ok(v)
        }
        Some("board_metrics") => {
            let goal = text(req, "goal", 64)?;
            let chosen = metrics::parse(&text(req, "metrics", 120)?)?;
            edit(home, |b| {
                let g = b
                    .goals
                    .iter_mut()
                    .find(|g| g.id == goal)
                    .ok_or("goal_not_found")?;
                g.metrics = chosen;
                Ok(())
            })?;
            let (board, cache) = read(home);
            Ok(view(&board, &cache))
        }
        Some("board_guess") => {
            let goal = text(req, "goal", 64)?;
            // An empty text clears the guess.
            let raw = req["text"].as_str().ok_or("invalid_request")?;
            let guess = if raw.trim().is_empty() {
                None
            } else {
                Some(Guess {
                    text: clean(raw, MAX_GUESS),
                    at: now(),
                })
            };
            edit(home, |b| {
                let g = b
                    .goals
                    .iter_mut()
                    .find(|g| g.id == goal)
                    .ok_or("goal_not_found")?;
                g.guess = guess;
                Ok(())
            })?;
            let (board, cache) = read(home);
            Ok(view(&board, &cache))
        }
        Some("board_remove") => {
            let goal = text(req, "goal", 64)?;
            edit(home, |b| {
                let before = b.goals.len();
                b.goals.retain(|g| g.id != goal);
                (b.goals.len() < before)
                    .then_some(())
                    .ok_or("goal_not_found".into())
            })?;
            let (board, cache) = read(home);
            Ok(view(&board, &cache))
        }
        Some("board_item") => {
            let goal = text(req, "goal", 64)?;
            let item = text(req, "text", MAX_TEXT)?;
            let id = new_id()?;
            edit(home, |b| {
                let items = list_items(b, &goal)?;
                if items.len() >= MAX_LIST_ITEMS {
                    return Err("too_many_items".into());
                }
                items.push(ListItem {
                    id,
                    text: item,
                    state: State::Open,
                    updated_at: now(),
                });
                Ok(())
            })?;
            let (board, cache) = read(home);
            Ok(view(&board, &cache))
        }
        Some("board_check") => {
            let goal = text(req, "goal", 64)?;
            let item = text(req, "item", 64)?;
            let state = match req["state"].as_str() {
                Some("open") => State::Open,
                Some("in_progress") => State::InProgress,
                Some("done") => State::Done,
                Some("delete") => {
                    edit(home, |b| {
                        let items = list_items(b, &goal)?;
                        let before = items.len();
                        items.retain(|i| i.id != item);
                        (items.len() < before)
                            .then_some(())
                            .ok_or("item_not_found".into())
                    })?;
                    let (board, cache) = read(home);
                    return Ok(view(&board, &cache));
                }
                _ => return Err("invalid_state".into()),
            };
            edit(home, |b| {
                let row = list_items(b, &goal)?
                    .iter_mut()
                    .find(|i| i.id == item)
                    .ok_or("item_not_found")?;
                row.state = state;
                row.updated_at = now();
                Ok(())
            })?;
            let (board, cache) = read(home);
            Ok(view(&board, &cache))
        }
        Some("board_rename") => {
            let goal = text(req, "goal", 64)?;
            let item = text(req, "item", 64)?;
            let title = text(req, "text", MAX_TEXT)?;
            edit(home, |b| {
                let row = list_items(b, &goal)?
                    .iter_mut()
                    .find(|i| i.id == item)
                    .ok_or("item_not_found")?;
                row.text = title;
                row.updated_at = now();
                Ok(())
            })?;
            let (board, cache) = read(home);
            Ok(view(&board, &cache))
        }
        _ => Err("unsupported".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        dir
    }

    #[test]
    fn list_goal_round_trip() {
        let dir = home();
        let h = dir.path();
        let v = request(h, &json!({"op":"board_add","source":"list","name":"Today"})).unwrap();
        let goal = v["added"].as_str().unwrap().to_owned();
        request(
            h,
            &json!({"op":"board_item","goal":goal,"text":"Write the panel"}),
        )
        .unwrap();
        let v = request(h, &json!({"op":"board_item","goal":goal,"text":"Ship it"})).unwrap();
        let item = v["lanes"][0]["items"][0]["key"]
            .as_str()
            .unwrap()
            .to_owned();
        let v = request(
            h,
            &json!({"op":"board_check","goal":goal,"item":item,"state":"done"}),
        )
        .unwrap();
        assert_eq!(v["progress"]["overall"]["done"], 1);
        assert_eq!(v["progress"]["overall"]["percent"], 50);
        assert_eq!(v["kanban"]["columns"][2]["count"], 1);
        assert_eq!(v["fetched_at"], Value::Null);
        let mode = fs::metadata(h.join("board.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        let v = request(
            h,
            &json!({"op":"board_check","goal":goal,"item":item,"state":"delete"}),
        )
        .unwrap();
        assert_eq!(v["progress"]["overall"]["total"], 1);
        assert_eq!(
            v["metrics"][0]["show"],
            json!(["percent", "finish", "blocked"])
        );
        let v = request(
            h,
            &json!({"op":"board_metrics","goal":goal,"metrics":"finish,quiet"}),
        )
        .unwrap();
        assert_eq!(v["metrics"][0]["show"], json!(["finish", "quiet"]));
        assert!(
            request(
                h,
                &json!({"op":"board_metrics","goal":goal,"metrics":"speed"})
            )
            .is_err()
        );
        let v = request(
            h,
            &json!({"op":"board_guess","goal":goal,"text":"Late January"}),
        )
        .unwrap();
        assert_eq!(v["metrics"][0]["guess"]["text"], "Late January");
        let v = request(h, &json!({"op":"board_guess","goal":goal,"text":""})).unwrap();
        assert_eq!(v["metrics"][0]["guess"], Value::Null);
        let v = request(h, &json!({"op":"board_remove","goal":goal})).unwrap();
        assert_eq!(v["goals"], json!([]));
    }

    #[test]
    fn list_item_rename() {
        let dir = home();
        let h = dir.path();
        let v = request(h, &json!({"op":"board_add","source":"list","name":"Today"})).unwrap();
        let goal = v["added"].as_str().unwrap().to_owned();
        let v = request(
            h,
            &json!({"op":"board_item","goal":goal,"text":"Write the panel"}),
        )
        .unwrap();
        let item = v["lanes"][0]["items"][0]["key"]
            .as_str()
            .unwrap()
            .to_owned();
        let v = request(
            h,
            &json!({"op":"board_rename","goal":goal,"item":item,"text":"  Write the harbor panel "}),
        )
        .unwrap();
        assert_eq!(v["lanes"][0]["items"][0]["title"], "Write the harbor panel");
        assert_eq!(v["lanes"][0]["items"][0]["key"], item);
        for bad in [
            json!({"op":"board_rename","goal":goal,"item":item,"text":"   "}),
            json!({"op":"board_rename","goal":goal,"item":item,"text":"x".repeat(MAX_TEXT + 1)}),
            json!({"op":"board_rename","goal":goal,"item":item}),
            json!({"op":"board_rename","goal":goal,"item":"nope","text":"Ship it"}),
        ] {
            assert!(request(h, &bad).is_err(), "{bad}");
        }
        let v = request(h, &json!({"op":"board_add","source":"repo","repo":"a/b"})).unwrap();
        let repo = v["added"].as_str().unwrap().to_owned();
        assert_eq!(
            request(
                h,
                &json!({"op":"board_rename","goal":repo,"item":item,"text":"Ship it"})
            ),
            Err("not_a_list".into())
        );
    }

    #[test]
    fn file_goal_reads_checklist() {
        let dir = home();
        let h = dir.path();
        let road = h.join("ROADMAP.md");
        fs::write(
            &road,
            "## Milestone 1\n- [x] Rooms\n- [ ] Field test\n## Milestone 2\n- [ ] Groups\n",
        )
        .unwrap();
        request(
            h,
            &json!({"op":"board_add","source":"file","path":road.to_str().unwrap()}),
        )
        .unwrap();
        let v = request(h, &json!({"op":"board_refresh"})).unwrap();
        assert_eq!(v["progress"]["lanes"][0]["name"], "Milestone 1");
        assert_eq!(v["progress"]["lanes"][0]["percent"], 50);
        assert_eq!(v["progress"]["overall"]["total"], 3);
        assert!(v["fetched_at"].is_u64());
        fs::write(h.join("notes.json"), "{}").unwrap();
        assert_eq!(
            request(
                h,
                &json!({"op":"board_add","source":"file","path":h.join("notes.json").to_str().unwrap()})
            ),
            Err("file_must_be_markdown".into())
        );
    }

    #[test]
    fn refuses_bad_input() {
        let dir = home();
        let h = dir.path();
        for bad in [
            json!({"op":"board_add","source":"repo","repo":"a/b/c"}),
            json!({"op":"board_add","source":"repo","repo":"../x"}),
            json!({"op":"board_add","source":"project","owner":"o","number":"x"}),
            json!({"op":"board_add","source":"shell","repo":"a/b"}),
            json!({"op":"board_add","source":"label","repo":"a/b"}),
            json!({"op":"board_item","goal":"nope","text":"x"}),
        ] {
            assert!(request(h, &bad).is_err(), "{bad}");
        }
        request(h, &json!({"op":"board_add","source":"repo","repo":"a/b"})).unwrap();
        assert_eq!(
            request(h, &json!({"op":"board_add","source":"repo","repo":"a/b"})),
            Err("goal_exists".into())
        );
        let v = request(h, &json!({"op":"board"})).unwrap();
        assert_eq!(v["lanes"][0]["name"], "a/b");
    }
}
