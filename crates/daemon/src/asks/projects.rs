//! Local only. Room bindings refer to projects by name. The provider receives
//! labels and selected evidence, never the library or an absolute folder path.
use super::*;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Folder {
    pub path: PathBuf,
    pub dev: u64,
    pub ino: u64,
}

impl Folder {
    pub fn open(raw: &str) -> Result<Self, String> {
        let path = match raw.strip_prefix("~/") {
            Some(tail) => std::env::home_dir().ok_or("invalid_folder")?.join(tail),
            None => PathBuf::from(raw),
        };
        if !path.is_absolute()
            || raw.chars().any(char::is_control)
            || path.canonicalize().ok().as_ref() != Some(&path)
            || path.parent().is_none()
            || std::env::home_dir().as_ref() == Some(&path)
        {
            return Err(fail("invalid_folder"));
        }
        let meta = fs::metadata(&path).map_err(|_| fail("invalid_folder"))?;
        if !meta.is_dir() {
            return Err(fail("invalid_folder"));
        }
        Ok(Self {
            path,
            dev: meta.dev(),
            ino: meta.ino(),
        })
    }

    pub fn current(&self) -> bool {
        self.path.canonicalize().ok().as_ref() == Some(&self.path)
            && fs::metadata(&self.path)
                .is_ok_and(|m| m.is_dir() && m.dev() == self.dev && m.ino() == self.ino)
    }
}

pub(crate) struct Source {
    pub label: String,
    pub folder: Folder,
}

pub(super) type Library = BTreeMap<String, Vec<Folder>>;

pub(super) fn resolve(library: &Library, names: &[String]) -> Result<Vec<Source>, String> {
    let mut sources = Vec::new();
    let mut seen = BTreeSet::new();
    for name in names {
        let folders = library.get(name).ok_or("unknown_project")?;
        for (index, folder) in folders.iter().enumerate() {
            if !seen.insert((folder.dev, folder.ino)) {
                return Err(fail("duplicate_folder"));
            }
            let basename = folder
                .path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            let label = format!("{name} · {} · {basename}", index + 1);
            sources.push(Source {
                label,
                folder: folder.clone(),
            });
        }
    }
    if sources.is_empty() || sources.len() > 8 {
        return Err(fail("folder_count"));
    }
    Ok(sources)
}

pub(super) fn library(s: &State) -> Value {
    Value::Array(
        s.projects
            .iter()
            .map(|(name, folders)| {
                json!({
                    "name":name, "folders":folders.iter().map(|f| &f.path).collect::<Vec<_>>(),
                    "rooms":s.rooms.values().filter(|b| b.projects.contains(name)).count()
                })
            })
            .collect(),
    )
}

// A changed scope cannot inherit approval or publish a previously prepared draft.
pub(super) fn invalidate(s: &mut State, room: &str) -> Vec<String> {
    s.memory.forget(room);
    let mut cancelled = Vec::new();
    for (id, e) in &mut s.queue {
        if e.room == room
            && matches!(
                e.phase,
                Phase::Running | Phase::Review | Phase::Checking | Phase::Publishing
            )
        {
            if e.phase == Phase::Running {
                cancelled.push(id.clone());
            }
            e.phase = Phase::Cancelled;
            e.answer = None;
        }
    }
    cancelled
}

pub(super) fn change(s: &mut State, req: &Value) -> Result<Value, String> {
    let name = raw(req, "name")?.trim();
    let previous = req.get("previous").and_then(Value::as_str);
    if name.is_empty()
        || name.len() > 64
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ','))
        || looks_secret(name)
    {
        return Err(fail("invalid_project_name"));
    }
    if let Some(old) = previous
        && !s.projects.contains_key(old)
    {
        return Err(fail("unknown_project"));
    }
    let affected: Vec<_> = s
        .rooms
        .iter()
        .filter(|(_, b)| b.projects.iter().any(|p| Some(p.as_str()) == previous))
        .map(|(id, _)| id.clone())
        .collect();
    if req["op"] == "project_remove" {
        if s.rooms
            .values()
            .any(|b| b.projects.iter().any(|p| p == name))
        {
            return Err(fail("project_in_use"));
        }
        s.projects.remove(name).ok_or("unknown_project")?;
        return Ok(json!({"removed":true}));
    }
    if s.projects
        .keys()
        .any(|n| Some(n.as_str()) != previous && n.eq_ignore_ascii_case(name))
    {
        return Err(fail("duplicate_project"));
    }
    if !affected.is_empty() && req["confirm_rooms"].as_u64() != Some(affected.len() as u64) {
        return Err(fail("project_in_use"));
    }
    let paths = req["folders"]
        .as_array()
        .filter(|a| (1..=8).contains(&a.len()))
        .ok_or("folder_count")?;
    let folders = paths
        .iter()
        .map(|p| Folder::open(p.as_str().ok_or("invalid_folder")?))
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(old) = previous {
        s.projects.remove(old);
    }
    if s.projects.len() >= 64 {
        return Err(fail("too_many_projects"));
    }
    s.projects.insert(name.into(), folders);
    resolve(&s.projects, &[name.to_owned()])?;
    let mut cancelled = Vec::new();
    for room in affected {
        cancelled.extend(invalidate(s, &room));
        let b = s.rooms.get_mut(&room).ok_or("unknown_room")?;
        for p in &mut b.projects {
            if Some(p.as_str()) == previous {
                *p = name.into();
            }
        }
        let roots = resolve(&s.projects, &b.projects)?;
        b.project = roots[0].folder.path.clone();
        b.project_dev = roots[0].folder.dev;
        b.project_ino = roots[0].folder.ino;
        b.epoch = b.epoch.saturating_add(1);
        b.level = Level::Ask;
        b.trusted.clear();
        b.rules.clear();
        b.holds = 0;
        b.stepped_down = false;
    }
    Ok(json!({"saved":true,"cancelled":cancelled}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rooms_share_named_folders_and_changes_revoke_pending_access() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let (api, web, docs) = (home.join("api"), home.join("web"), home.join("docs"));
        for path in [&api, &web, &docs] {
            fs::create_dir(path).unwrap();
        }
        let first = "a".repeat(32);
        let second = "b".repeat(32);
        let peer = "c".repeat(64);
        let id = "d".repeat(32);
        let run = |v: Value| request(&home, &v);
        run(json!({"op":"project_save","name":"App","folders":[api,web]})).unwrap();
        run(json!({"op":"project_save","name":"Docs","folders":[docs]})).unwrap();
        for (room, names) in [(&first, vec!["App", "Docs"]), (&second, vec!["App"])] {
            run(json!({"op":"ask_binding","room":room,"provider":"codex","projects":names}))
                .unwrap();
        }
        assert!(run(json!({"op":"project_remove","name":"App"})).is_err());
        let settings = |room: &str| run(json!({"op":"ask_settings","room":room})).unwrap();
        assert_eq!(settings(&first)["library"][0]["rooms"], 2);
        run(json!({"op":"ask_trust","room":first,"member":peer,"enabled":true})).unwrap();
        assert!(
            enqueue_verified(&home, &id, &first, &peer, "Where is the guide?", clock()).unwrap()
        );
        run(json!({"op":"ask_review","request_id":id,"decision":"prepare"})).unwrap();
        let job = next(&home, &[]).unwrap().unwrap();
        assert_eq!(job.sources.len(), 3);
        assert!(job.sources[2].label.contains("Docs"));
        let mut edit =
            json!({"op":"project_save","previous":"App","name":"Product","folders":[web]});
        assert!(run(edit.clone()).is_err());
        assert_eq!(settings(&first)["projects"], json!(["App", "Docs"]));
        edit["confirm_rooms"] = json!(2);
        assert_eq!(run(edit).unwrap()["cancelled"], json!([id]));
        assert_eq!(settings(&second)["projects"], json!(["Product"]));
        assert_eq!(settings(&first)["trusted"], json!([]));
        assert_eq!(settings(&first)["project"], json!(web));
        let inbox = run(json!({"op":"ask_inbox"})).unwrap();
        assert_eq!(inbox[0]["status"], "cancelled");
        assert!(inbox[0]["answer"].is_null());
        assert!(next(&home, &[]).unwrap().is_none());
        for room in [&first, &second] {
            run(json!({"op":"ask_binding","room":room,"provider":"codex","projects":[]})).unwrap();
            assert_eq!(settings(room)["configured"], false);
        }
        run(json!({"op":"project_remove","name":"Product"})).unwrap();
        assert!(web.is_dir());
    }
}
