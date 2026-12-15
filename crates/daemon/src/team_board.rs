//! Team board (#78), the owner's side: per-room share rules, the exact
//! update a room would get, written summaries waiting for approval, and the
//! teammates' updates this app has received. Nothing is stored on a relay.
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
    time::{SystemTime, UNIX_EPOCH},
};

type Out<T> = Result<T, String>;
const MAX_ROOMS: usize = 50;
const MAX_MEMBERS: usize = 100;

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

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    rooms: BTreeMap<String, RoomShare>,
    #[serde(default)]
    received: BTreeMap<String, Vec<Received>>,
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

/// Stores a teammate's update for a room, newest per member. The room
/// layer calls this only for a signed message from an admitted member.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn ingest(
    home: &Path,
    room_id: &str,
    member: &str,
    name: &str,
    text: &str,
) -> Out<bool> {
    if !valid_id(room_id, 32) || !valid_id(member, 64) {
        return Err("invalid".into());
    }
    let update = team::decode(text)?;
    edit(home, |s| {
        if !s.received.contains_key(room_id) && s.received.len() >= MAX_ROOMS {
            return Err("too_many_rooms".into());
        }
        let all = s.received.entry(room_id.to_owned()).or_default();
        if all.len() >= MAX_MEMBERS && !all.iter().any(|r| r.member == member) {
            return Err("too_many_members".into());
        }
        Ok(team::keep_newest(
            all,
            Received {
                member: member.to_owned(),
                name: clean(name, 40),
                received_at: now(),
                update,
            },
        ))
    })
}

pub(crate) fn request(home: &Path, req: &Value) -> Out<Value> {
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
            let saved: Saved = read_private(&path(home));
            let mut v = team::combine(
                saved.received.get(&room_id).map_or(&[][..], Vec::as_slice),
                now(),
            );
            v["room"] = json!(room_id);
            Ok(v)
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
    fn received_updates_combine_per_room() {
        let h = home();
        let text =
            r#"{"v":1,"at":10,"goals":[{"name":"G","total":4,"done":1,"doing":1,"blocked":0}]}"#;
        assert!(ingest(h.path(), ROOM, MEMBER, "Ada", text).unwrap());
        assert!(!ingest(h.path(), ROOM, MEMBER, "Ada", text).unwrap());
        assert!(ingest(h.path(), ROOM, MEMBER, "Ada", "{}").is_err());
        let v = request(h.path(), &json!({"op":"team_board","room":ROOM})).unwrap();
        assert_eq!(v["people"][0]["name"], "Ada");
        assert_eq!(v["people"][0]["stale"], true);
        let other = "fedcba9876543210fedcba9876543210";
        let v = request(h.path(), &json!({"op":"team_board","room":other})).unwrap();
        assert_eq!(v["people"].as_array().unwrap().len(), 0);
    }
}
