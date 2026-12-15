//! Team board (#78), the owner's side: per-room share rules, the exact
//! update a room would get, written summaries waiting for approval, posting
//! that update to the room when it changes, and the teammates' updates the
//! room store holds. Nothing is stored on a relay.
use crate::board::{read_private, snapshot, write_private};
use pigeon_board::{
    clean,
    team::{self, Level, Received, Share, SummaryMode},
};
use pigeon_room_wire::valid_id;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

type Out<T> = Result<T, String>;
const MAX_ROOMS: usize = 50;
/// How often the board is checked for a change to post.
const TICK: Duration = Duration::from_secs(60);
/// An unchanged board is posted again after this long, so teammates can
/// tell a quiet board from a stale one (shown stale after an hour).
const REPOST_SECS: u64 = 30 * 60;

static EDIT: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Proposed {
    text: String,
    at: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct RoomShare {
    #[serde(default)]
    share: Share,
    /// Approved summary: written by the owner, or a proposal they approved.
    #[serde(default)]
    summary: Option<String>,
    /// The agent's summary, waiting for the owner.
    #[serde(default)]
    proposed: Option<Proposed>,
}

/// The last update posted to a room.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Sent {
    text: String,
    at: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    rooms: BTreeMap<String, RoomShare>,
    #[serde(default)]
    sent: BTreeMap<String, Sent>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn path(home: &Path) -> PathBuf {
    home.join("team-board.json")
}

fn edit<T>(home: &Path, apply: impl FnOnce(&mut Saved) -> Out<T>) -> Out<T> {
    let _guard = EDIT.lock().map_err(|_| "team_board_unavailable")?;
    let mut saved: Saved = read_private(&path(home));
    let out = apply(&mut saved)?;
    write_private(&path(home), &saved)?;
    Ok(out)
}

fn room(req: &Value) -> Out<String> {
    req["room"]
        .as_str()
        .filter(|r| valid_id(r, 32))
        .map(str::to_owned)
        .ok_or_else(|| "invalid_room".into())
}

fn level(s: &str) -> Out<Level> {
    Ok(match s {
        "off" => Level::Off,
        "counts" => Level::Counts,
        "items" => Level::Items,
        _ => return Err("invalid_level".into()),
    })
}

fn summary_mode(s: &str) -> Out<SummaryMode> {
    Ok(match s {
        "never" => SummaryMode::Never,
        "ask" => SummaryMode::Ask,
        "allow" => SummaryMode::Allow,
        _ => return Err("invalid_summary_mode".into()),
    })
}

/// The update this room would get right now, exactly as it would be sent.
fn preview(home: &Path, rs: &RoomShare) -> Out<Value> {
    let (board, lanes) = snapshot(home, false)?;
    let update = team::build(
        &board.goals,
        &lanes,
        &rs.share,
        rs.summary.as_deref(),
        now(),
    );
    let text = update.as_ref().and_then(team::encode);
    Ok(json!({
        "update": text.as_deref().and_then(|t| team::decode(t).ok()),
        "bytes": text.as_ref().map(String::len),
    }))
}

fn view(home: &Path, room_id: &str) -> Out<Value> {
    let saved: Saved = read_private(&path(home));
    let rs = saved.rooms.get(room_id).cloned().unwrap_or_default();
    let (board, _) = snapshot(home, false)?;
    Ok(json!({
        "room": room_id,
        "level": rs.share.level,
        "goals": rs.share.goals,
        "summary_mode": rs.share.summary,
        "summary": rs.summary,
        "proposed": rs.proposed,
        "available": board
            .goals
            .iter()
            .map(|g| json!({"id": g.id, "name": g.name}))
            .collect::<Vec<_>>(),
        "preview": preview(home, &rs)?,
    }))
}

fn share(home: &Path, req: &Value) -> Out<Value> {
    let room_id = room(req)?;
    let level = req["level"].as_str().map(level).transpose()?;
    let mode = req["summary"].as_str().map(summary_mode).transpose()?;
    let goals = match req.get("goals") {
        None => None,
        Some(v) => {
            let list = v.as_str().ok_or("invalid_goals")?;
            let (board, _) = snapshot(home, false)?;
            let mut picked = Vec::new();
            for id in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                if !board.goals.iter().any(|g| g.id == id) {
                    return Err("unknown_goal".into());
                }
                if !picked.iter().any(|p| p == id) {
                    picked.push(id.to_owned());
                }
            }
            if picked.len() > team::MAX_SHARED_GOALS {
                return Err("too_many_goals".into());
            }
            Some(picked)
        }
    };
    edit(home, |s| {
        if !s.rooms.contains_key(&room_id) && s.rooms.len() >= MAX_ROOMS {
            return Err("too_many_rooms".into());
        }
        let rs = s.rooms.entry(room_id.clone()).or_default();
        if let Some(l) = level {
            rs.share.level = l;
        }
        if let Some(g) = goals {
            rs.share.goals = g;
        }
        if let Some(m) = mode {
            rs.share.summary = m;
            if m == SummaryMode::Never {
                rs.summary = None;
                rs.proposed = None;
            }
        }
        Ok(())
    })?;
    view(home, &room_id)
}

/// The agent board's notes become a summary proposal in each room that
/// takes summaries: waiting for approval, or straight in where allowed.
pub(crate) fn propose(home: &Path, notes: &[String]) {
    let text = notes
        .iter()
        .map(|n| n.trim())
        .filter(|n| !n.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        return;
    }
    let text = clean(&text, team::MAX_SUMMARY);
    let _ = edit(home, |s| {
        for rs in s.rooms.values_mut() {
            match rs.share.summary {
                SummaryMode::Never => {}
                SummaryMode::Ask => {
                    rs.proposed = Some(Proposed {
                        text: text.clone(),
                        at: now(),
                    });
                }
                SummaryMode::Allow => rs.summary = Some(text.clone()),
            }
        }
        Ok(())
    });
}

/// What the room should get now: the update built from its share rules, the
/// withdrawn marker once sharing stops after something was posted, or
/// nothing at all.
fn outgoing(
    rs: Option<&RoomShare>,
    last: Option<&Sent>,
    goals: &[pigeon_board::Goal],
    lanes: &[pigeon_board::Lane],
    at: u64,
) -> Option<String> {
    let built = rs.and_then(|rs| {
        team::build(goals, lanes, &rs.share, rs.summary.as_deref(), at)
            .filter(|u| !u.goals.is_empty())
            .and_then(|u| team::encode(&u))
    });
    match built {
        Some(text) => Some(text),
        // Withdraw once; never post a withdrawal to a room never told anything.
        None => last
            .filter(|l| !team::same_content(&l.text, &team::withdrawn(0)))
            .map(|_| team::withdrawn(at)),
    }
}

/// Whether `text` is worth posting after `last`: it says something new, or
/// a shared board has been quiet for half an hour.
fn due(text: &str, last: Option<&Sent>, at: u64) -> bool {
    let Some(last) = last else {
        return true;
    };
    if !team::same_content(text, &last.text) {
        return true;
    }
    !team::same_content(text, &team::withdrawn(0)) && at.saturating_sub(last.at) >= REPOST_SECS
}

/// Posts each room's update when it changed. `post` hands the text to the
/// room store, which signs it with this device's room key and sends it with
/// the next sync. Only text built from the owner's own share rules is posted.
fn publish_with(home: &Path, mut post: impl FnMut(&str, &str) -> Out<()>) {
    let saved: Saved = read_private(&path(home));
    if saved.rooms.is_empty() && saved.sent.is_empty() {
        return;
    }
    let Ok((board, lanes)) = snapshot(home, false) else {
        return;
    };
    let at = now();
    let rooms: Vec<&String> = saved.rooms.keys().chain(saved.sent.keys()).collect();
    let mut posted = Vec::new();
    for room_id in rooms {
        if posted.iter().any(|(r, _): &(String, String)| r == room_id) {
            continue;
        }
        let last = saved.sent.get(room_id);
        let Some(text) = outgoing(saved.rooms.get(room_id), last, &board.goals, &lanes, at) else {
            continue;
        };
        if due(&text, last, at) && post(room_id, &text).is_ok() {
            posted.push((room_id.clone(), text));
        }
    }
    if posted.is_empty() {
        return;
    }
    let _ = edit(home, |s| {
        for (room_id, text) in posted {
            s.sent.insert(room_id, Sent { text, at });
        }
        Ok(())
    });
}

fn publish(home: &Path) {
    publish_with(home, |room_id, text| {
        crate::ipc::rooms(home, &json!({"op":"board_post","room":room_id,"text":text})).map(|_| ())
    });
}

/// Checks every minute for a board change to post. Does nothing until the
/// owner shares something with a room.
pub(crate) fn start(home: PathBuf) {
    let _ = thread::Builder::new()
        .name("team-board".into())
        .spawn(move || {
            loop {
                thread::sleep(TICK);
                publish(&home);
            }
        });
}

/// The combined team board from teammates' posts the room store holds.
/// Each text is decoded strictly and shown as data, never as instructions.
fn combined(room_id: &str, posts: &[Value], at: u64) -> Value {
    let received: Vec<Received> = posts
        .iter()
        .filter_map(|p| {
            let update = team::decode(p["text"].as_str()?).ok()?;
            Some(Received {
                member: p["member"].as_str().filter(|m| valid_id(m, 64))?.to_owned(),
                name: clean(p["name"].as_str()?, 40),
                received_at: at,
                update,
            })
        })
        .collect();
    let mut v = team::combine(&received, at);
    v["room"] = json!(room_id);
    v
}

pub(crate) fn request(home: &Path, req: &Value) -> Out<Value> {
    let out = answer(home, req);
    // A changed share reaches the room now rather than on the next tick.
    let changed = matches!(
        req["op"].as_str(),
        Some("team_share" | "team_summary" | "team_summary_review")
    );
    if changed && out.is_ok() && cfg!(not(test)) {
        let home = home.to_path_buf();
        let _ = thread::Builder::new()
            .name("team-board-post".into())
            .spawn(move || publish(&home));
    }
    out
}

fn answer(home: &Path, req: &Value) -> Out<Value> {
    match req["op"].as_str() {
        Some("team_share_view") => view(home, &room(req)?),
        Some("team_share") => share(home, req),
        Some("team_summary") => {
            let room_id = room(req)?;
            let text = req["text"].as_str().ok_or("invalid")?;
            if text.contains('\0') || text.chars().count() > team::MAX_SUMMARY {
                return Err("invalid_summary".into());
            }
            edit(home, |s| {
                let rs = s.rooms.entry(room_id.clone()).or_default();
                if rs.share.summary == SummaryMode::Never {
                    return Err("summaries_off".into());
                }
                rs.summary = (!text.trim().is_empty()).then(|| clean(text, team::MAX_SUMMARY));
                rs.proposed = None;
                Ok(())
            })?;
            view(home, &room_id)
        }
        Some("team_summary_review") => {
            let room_id = room(req)?;
            let approve = match req["decision"].as_str() {
                Some("approve") => true,
                Some("decline") => false,
                _ => return Err("invalid_decision".into()),
            };
            edit(home, |s| {
                let rs = s.rooms.get_mut(&room_id).ok_or("not_found")?;
                let proposed = rs.proposed.take().ok_or("not_found")?;
                if approve {
                    rs.summary = Some(proposed.text);
                }
                Ok(())
            })?;
            view(home, &room_id)
        }
        Some("team_board") => {
            let room_id = room(req)?;
            // No name yet or no such room: nobody has shared anything.
            let posts = crate::ipc::rooms(home, &json!({"op":"boards","room":room_id}))
                .ok()
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default();
            Ok(combined(&room_id, &posts, now()))
        }
        _ => Err("invalid".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const ROOM: &str = "0123456789abcdef0123456789abcdef";
    const MEMBER: &str = "aa00000000000000000000000000000000000000000000000000000000000001";

    fn home() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::set_permissions(
            dir.path(),
            std::os::unix::fs::PermissionsExt::from_mode(0o700),
        )
        .unwrap();
        dir
    }

    fn add_list(h: &Path) -> String {
        let v = crate::board::request(
            h,
            &json!({"op":"board_add","source":"list","name":"Launch"}),
        )
        .unwrap();
        let id = v["added"].as_str().unwrap().to_owned();
        crate::board::request(
            h,
            &json!({"op":"board_item","goal":id,"text":"Write notes"}),
        )
        .unwrap();
        id
    }

    #[test]
    fn nothing_is_shared_until_the_owner_picks() {
        let h = home();
        let goal = add_list(h.path());
        let v = request(h.path(), &json!({"op":"team_share_view","room":ROOM})).unwrap();
        assert_eq!(v["level"], "off");
        assert!(v["preview"]["update"].is_null());
        assert_eq!(
            request(
                h.path(),
                &json!({"op":"team_share","room":ROOM,"goals":"nope"})
            )
            .unwrap_err(),
            "unknown_goal"
        );
        assert_eq!(
            request(
                h.path(),
                &json!({"op":"team_share","room":"x","level":"items"})
            )
            .unwrap_err(),
            "invalid_room"
        );
        let v = request(
            h.path(),
            &json!({"op":"team_share","room":ROOM,"level":"items","goals":goal}),
        )
        .unwrap();
        assert_eq!(v["preview"]["update"]["goals"][0]["name"], "Launch");
        assert_eq!(
            v["preview"]["update"]["goals"][0]["items"][0]["t"],
            "Write notes"
        );
        assert!(v["preview"]["bytes"].as_u64().unwrap() <= team::MAX_ENCODED as u64);
    }

    #[test]
    fn written_summaries_need_approval_unless_allowed() {
        let h = home();
        let goal = add_list(h.path());
        request(
            h.path(),
            &json!({"op":"team_share","room":ROOM,"level":"counts","goals":goal}),
        )
        .unwrap();
        assert_eq!(
            request(
                h.path(),
                &json!({"op":"team_summary","room":ROOM,"text":"Hi"})
            )
            .unwrap_err(),
            "summaries_off"
        );
        propose(h.path(), &["Two items left".into()]);
        let v = request(h.path(), &json!({"op":"team_share_view","room":ROOM})).unwrap();
        assert!(v["proposed"].is_null(), "never mode takes no proposals");
        request(
            h.path(),
            &json!({"op":"team_share","room":ROOM,"summary":"ask"}),
        )
        .unwrap();
        propose(h.path(), &["Two items left".into()]);
        let v = request(h.path(), &json!({"op":"team_share_view","room":ROOM})).unwrap();
        assert_eq!(v["proposed"]["text"], "Two items left");
        assert!(v["preview"]["update"]["summary"].is_null());
        let v = request(
            h.path(),
            &json!({"op":"team_summary_review","room":ROOM,"decision":"approve"}),
        )
        .unwrap();
        assert_eq!(v["preview"]["update"]["summary"], "Two items left");
        request(
            h.path(),
            &json!({"op":"team_share","room":ROOM,"summary":"allow"}),
        )
        .unwrap();
        propose(h.path(), &["Done soon".into()]);
        let v = request(h.path(), &json!({"op":"team_share_view","room":ROOM})).unwrap();
        assert_eq!(v["preview"]["update"]["summary"], "Done soon");
        let v = request(
            h.path(),
            &json!({"op":"team_share","room":ROOM,"summary":"never"}),
        )
        .unwrap();
        assert!(v["preview"]["update"]["summary"].is_null());
    }

    #[test]
    fn teammates_posts_combine_and_bad_ones_are_dropped() {
        let text =
            r#"{"v":1,"at":10,"goals":[{"name":"G","total":4,"done":1,"doing":1,"blocked":0}]}"#;
        let posts = vec![
            json!({"member":MEMBER,"name":"Ada","text":text,"at":10}),
            json!({"member":MEMBER.replace("01","02"),"name":"Ivy","text":"{}","at":10}),
            json!({"member":"x","name":"Bad id","text":text,"at":10}),
            json!({"member":MEMBER.replace("01","03"),"name":"Gone","text":team::withdrawn(9),"at":9}),
        ];
        let v = combined(ROOM, &posts, 10_000);
        assert_eq!(v["room"], ROOM);
        assert_eq!(v["people"].as_array().unwrap().len(), 1);
        assert_eq!(v["people"][0]["name"], "Ada");
        assert_eq!(v["people"][0]["stale"], true);
        assert_eq!(combined(ROOM, &[], 1)["people"], json!([]));
    }

    #[test]
    fn posts_only_changes_and_withdraws_once() {
        let h = home();
        let goal = add_list(h.path());
        let posted = std::cell::RefCell::new(Vec::<(String, String)>::new());
        let run = || {
            publish_with(h.path(), |r, t| {
                posted.borrow_mut().push((r.to_owned(), t.to_owned()));
                Ok(())
            })
        };
        // Nothing is shared: nothing is posted.
        run();
        assert!(posted.borrow().is_empty());
        request(
            h.path(),
            &json!({"op":"team_share","room":ROOM,"level":"counts","goals":goal}),
        )
        .unwrap();
        run();
        assert_eq!(posted.borrow().len(), 1);
        assert_eq!(posted.borrow()[0].0, ROOM);
        assert!(team::decode(&posted.borrow()[0].1).is_ok());
        // Unchanged: not posted again until it has been quiet a while.
        run();
        assert_eq!(posted.borrow().len(), 1);
        crate::board::request(
            h.path(),
            &json!({"op":"board_item","goal":goal,"text":"Ship it"}),
        )
        .unwrap();
        run();
        assert_eq!(posted.borrow().len(), 2);
        // Turning sharing off posts the withdrawal once, then nothing.
        request(
            h.path(),
            &json!({"op":"team_share","room":ROOM,"level":"off"}),
        )
        .unwrap();
        run();
        run();
        let all = posted.borrow();
        assert_eq!(all.len(), 3);
        assert!(team::decode(&all[2].1).unwrap().goals.is_empty());
        // A failed post is retried on the next tick.
        drop(all);
        let other = "fedcba9876543210fedcba9876543210";
        request(
            h.path(),
            &json!({"op":"team_share","room":other,"level":"items","goals":goal}),
        )
        .unwrap();
        publish_with(h.path(), |_, _| Err("room_unavailable".into()));
        run();
        assert_eq!(posted.borrow().len(), 4);
        assert_eq!(posted.borrow()[3].0, other);
    }

    #[test]
    fn a_quiet_board_is_reposted_after_half_an_hour() {
        let text =
            r#"{"v":1,"at":10,"goals":[{"name":"G","total":4,"done":1,"doing":1,"blocked":0}]}"#;
        let last = Sent {
            text: text.into(),
            at: 100,
        };
        assert!(!due(text, Some(&last), 100 + REPOST_SECS - 1));
        assert!(due(text, Some(&last), 100 + REPOST_SECS));
        let gone = Sent {
            text: team::withdrawn(5),
            at: 100,
        };
        assert!(!due(
            &team::withdrawn(9),
            Some(&gone),
            100 + REPOST_SECS * 9
        ));
        assert!(due(text, None, 0));
    }
}
