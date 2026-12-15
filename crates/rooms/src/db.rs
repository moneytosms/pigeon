use crate::*;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) type Fallible<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn random<const N: usize>() -> Fallible<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| "entropy")?;
    Ok(bytes)
}
#[cfg(test)]
pub(crate) fn tests_now() -> u64 {
    now()
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
/// Members keep a room this long past its scheduled end, by their own clock,
/// so that a host extension made just before the end can still arrive. The
/// host enforces the end itself with no grace.
const GRACE: u64 = 300;
/// How long a leaving member keeps trying to tell the host.
const LEAVE_WAIT: u64 = 60;
/// Room lifetime presets. Absent or "none" means the room lasts until the
/// host ends it.
fn lifetime(value: &Value) -> Fallible<Option<u64>> {
    match value {
        Value::Null => Ok(None),
        Value::String(s) => match s.as_str() {
            "none" => Ok(None),
            "24h" => Ok(Some(24 * 3600)),
            "48h" => Ok(Some(48 * 3600)),
            "7d" => Ok(Some(7 * 24 * 3600)),
            _ => Err("invalid lifetime".into()),
        },
        _ => Err("invalid lifetime".into()),
    }
}
fn wire_value(s: &Signed, id: &str, delivered: bool) -> Fallible<Value> {
    let mut msg = serde_json::to_value(&s.message)?;
    msg["mine"] = json!(s.message.author == id);
    msg["delivered"] = json!(delivered);
    Ok(msg)
}
pub struct State {
    pub db: Connection,
    pub me: String,
    pub key: SigningKey,
    pub name: String,
}
impl State {
    pub fn open(home: &Path, name: &str) -> Fallible<Self> {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
        let meta = home.symlink_metadata()?;
        if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 || home.canonicalize()? != home
        {
            return Err("unsafe home".into());
        }
        let path = home.join("teams.sqlite");
        if !path.try_exists()? {
            std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&path)?;
        }
        let file = path.symlink_metadata()?;
        if !file.is_file()
            || file.uid() != meta.uid()
            || file.nlink() != 1
            || file.permissions().mode() & 0o077 != 0
        {
            return Err("unsafe database".into());
        }
        let db = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        Self::initialize(db, name)
    }

    pub fn initialize(db: Connection, name: &str) -> Fallible<Self> {
        db.execute_batch("
        PRAGMA trusted_schema=OFF;
        PRAGMA secure_delete=ON;
        PRAGMA synchronous=FULL;
        CREATE TABLE IF NOT EXISTS identity(id INTEGER PRIMARY KEY CHECK(id=1),seed BLOB NOT NULL);
        CREATE TABLE IF NOT EXISTS rooms(id TEXT PRIMARY KEY,name TEXT NOT NULL,host TEXT NOT NULL,relay INTEGER NOT NULL,state TEXT NOT NULL,nonce TEXT,cursor INTEGER NOT NULL DEFAULT 0,seen INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS members(room TEXT,device TEXT,name TEXT NOT NULL,guest INTEGER NOT NULL,seen INTEGER NOT NULL,state TEXT NOT NULL,first_seq INTEGER NOT NULL DEFAULT 0,PRIMARY KEY(room,device));
        CREATE TABLE IF NOT EXISTS invites(room TEXT PRIMARY KEY,proof BLOB NOT NULL);
        CREATE TABLE IF NOT EXISTS events(seq INTEGER PRIMARY KEY AUTOINCREMENT,room TEXT,id TEXT,author TEXT,packet TEXT NOT NULL,delivered INTEGER NOT NULL,reply_to TEXT,UNIQUE(room,id),UNIQUE(room,reply_to));
        CREATE TABLE IF NOT EXISTS private_receipts(seq INTEGER PRIMARY KEY,recipient TEXT NOT NULL);
        CREATE INDEX IF NOT EXISTS by_room ON events(room,seq);
        CREATE INDEX IF NOT EXISTS by_ask_target ON events(
            room,json_extract(packet,'$.message.target'),json_extract(packet,'$.message.at'),seq
        ) WHERE delivered=1 AND reply_to IS NULL
            AND json_extract(packet,'$.message.kind')='human'
            AND json_extract(packet,'$.message.target') IS NOT NULL;
        ")?;
        Self::migrate_lifetime(&db)?;
        let mut seed = zeroize::Zeroizing::new([0u8; 32]);
        if let Some(bytes) = db
            .query_row("SELECT seed FROM identity WHERE id=1", [], |r| {
                r.get::<_, [u8; 32]>(0)
            })
            .optional()?
        {
            *seed = bytes;
        } else {
            *seed = random()?;
            db.execute("INSERT INTO identity VALUES(1,?)", [&seed[..]])?;
        }
        let key = SigningKey::from_bytes(&seed);
        let me = hex(&key.verifying_key().to_bytes());
        Ok(Self {
            db,
            me,
            key,
            name: name.to_owned(),
        })
    }

    /// Databases created before room lifetimes have no `ends` column.
    /// NULL means no scheduled end.
    fn migrate_lifetime(db: &Connection) -> Fallible<()> {
        let present: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('rooms') WHERE name='ends')",
            [],
            |r| r.get(0),
        )?;
        if !present {
            db.execute_batch("ALTER TABLE rooms ADD COLUMN ends INTEGER")?;
        }
        Ok(())
    }
    /// Delete a room's messages, receipts, roster and invites. Only the
    /// `rooms` row stays, as a tombstone with its ID, host, name and the
    /// given state, so `rooms` can say what happened to it.
    fn purge(db: &Connection, room: &str, state: &str) -> Fallible<()> {
        db.execute(
            "DELETE FROM private_receipts WHERE seq IN (SELECT seq FROM events WHERE room=?)",
            [room],
        )?;
        db.execute("DELETE FROM events WHERE room=?", [room])?;
        db.execute("DELETE FROM members WHERE room=?", [room])?;
        db.execute("DELETE FROM invites WHERE room=?", [room])?;
        db.execute(
            "UPDATE rooms SET state=?,nonce=NULL,cursor=0 WHERE id=?",
            params![state, room],
        )?;
        Ok(())
    }
    /// End every room whose scheduled end has passed and give up on leave
    /// notices the host never answered.
    pub fn expire(&mut self) -> Fallible<()> {
        let t = now();
        let tx = self.db.transaction()?;
        let due = {
            let mut st = tx.prepare(
                "SELECT id FROM rooms WHERE state IN ('open','pending') AND ends IS NOT NULL
                 AND ends <= ? - CASE WHEN host=? THEN 0 ELSE ? END",
            )?;
            let rows = st.query_map(params![t, self.me, GRACE], |r| r.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for room in due {
            Self::purge(&tx, &room, "ended")?;
        }
        tx.execute(
            "UPDATE rooms SET state='left' WHERE state='leaving' AND seen <= ?",
            [t.saturating_sub(LEAVE_WAIT)],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn remote_rooms(&self) -> Fallible<Vec<(String, String, u8)>> {
        let mut st = self.db.prepare(
            "SELECT id,host,relay FROM rooms WHERE host!=? AND state IN ('pending','open','leaving')",
        )?;
        let rows = st.query_map([&self.me], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn sync_request(&self, room: &str) -> Fallible<Request> {
        let (nonce, after, state): (Option<String>, u64, String) = self.db.query_row(
            "SELECT nonce,cursor,state FROM rooms WHERE id=? AND state IN ('pending','open','leaving')",
            [room],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if state == "leaving" {
            return Ok(Request {
                room: room.into(),
                name: self.name.clone(),
                guest: false,
                nonce: None,
                after: 0,
                post: None,
                leave: true,
            });
        }
        let raw: Option<String> = self
            .db
            .query_row(
                "SELECT packet FROM events WHERE room=? AND delivered=0 ORDER BY seq LIMIT 1",
                [room],
                |r| r.get(0),
            )
            .optional()?;
        // A renamed member may still have an unacknowledged message. Retry
        // the exact signed bytes with their original label until the host
        // acknowledges them. The next empty poll publishes the new label.
        let post: Option<Signed> = raw.map(|raw| serde_json::from_str(&raw)).transpose()?;
        let name = post.as_ref().map_or(&self.name, |p| &p.message.name);
        Ok(Request {
            room: room.into(),
            name: name.clone(),
            guest: false,
            nonce,
            after,
            post,
            leave: false,
        })
    }
    pub fn sync_apply(&mut self, host: &str, req: &Request, reply: Response) -> Fallible<()> {
        let room = &req.room;
        if !reply.verify(room, host, &self.me, req.after) {
            return Err("invalid host response".into());
        }
        if req.leave {
            // Any answer from the pinned host means it has seen the notice.
            self.db.execute(
                "UPDATE rooms SET state='left' WHERE id=? AND host=? AND state='leaving'",
                params![room, host],
            )?;
            return Ok(());
        }
        let tx = self.db.transaction()?;
        let updated=tx.execute("UPDATE rooms SET seen=? WHERE id=? AND host=? AND cursor=? AND state IN ('open','pending')",params![now(),room,host,req.after])?;
        if updated != 1 {
            return Err("stale".into());
        }
        match reply {
            Response::Pending => {}
            Response::Ended => {
                Self::purge(&tx, room, "ended")?;
                tx.execute(
                    "UPDATE rooms SET ends=?1 WHERE id=?2 AND (ends IS NULL OR ends>?1)",
                    params![now(), room],
                )?;
            }
            Response::Rejected { id } => {
                if req.post.as_ref().is_none_or(|p| p.message.id != id) {
                    return Err("unexpected refusal".into());
                }
                tx.execute("UPDATE events SET delivered=-1 WHERE room=? AND author=? AND id=? AND delivered=0", params![room,self.me,id])?;
            }
            Response::Declined | Response::Removed => {
                let state = if matches!(reply, Response::Removed) {
                    "removed"
                } else {
                    "declined"
                };
                tx.execute(
                    "UPDATE rooms SET state=?,nonce=NULL WHERE id=?",
                    params![state, room],
                )?;
                tx.execute("DELETE FROM members WHERE room=?", [room])?;
            }
            Response::Open {
                name,
                members,
                events,
                accepted,
                ends,
            } => {
                tx.execute(
                    "UPDATE rooms SET state='open',name=?,ends=?,nonce=NULL WHERE id=?",
                    params![name, ends, room],
                )?;
                tx.execute("DELETE FROM members WHERE room=?", [room])?;
                for m in members {
                    tx.execute(
                        "INSERT INTO members VALUES(?,?,?,?,?,'open',0)",
                        params![
                            room,
                            m.id,
                            m.name,
                            m.guest,
                            if m.online { now() } else { 0 }
                        ],
                    )?;
                }
                if let Some(id) = accepted {
                    if req.post.as_ref().is_none_or(|p| p.message.id != id) {
                        return Err("unexpected receipt".into());
                    }
                    tx.execute(
                        "UPDATE events SET delivered=1 WHERE room=? AND author=? AND id=?",
                        params![room, self.me, id],
                    )?;
                }
                for (n, event) in events {
                    if event.message.kind == "ask_status"
                        && Self::recipient(&tx, &event.message)? != self.me
                    {
                        return Err("receipt addressed to someone else".into());
                    }
                    Self::insert(&tx, &event, true)?;
                    tx.execute("UPDATE rooms SET cursor=? WHERE id=?", params![n, room])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }
    // Never trust a recipient named by the sender. Recover it from the
    // signed human question and require its intended responder's signature.
    fn recipient(tx: &Transaction<'_>, response: &Message) -> Fallible<String> {
        let prev: String = tx.query_row(
            "SELECT packet FROM events WHERE room=? AND id=?",
            params![response.room, response.reply_to],
            |r| r.get(0),
        )?;
        let parent: Signed = serde_json::from_str(&prev)?;
        if !parent.verify(&response.room)
            || parent.message.kind != "human"
            || parent.message.target.as_deref() != Some(&response.author)
        {
            return Err("not addressed".into());
        }
        Ok(parent.message.author)
    }
    fn insert(tx: &Transaction<'_>, signed: &Signed, delivered: bool) -> Fallible<()> {
        let m = &signed.message;
        let raw = serde_json::to_string(signed)?;
        let prior: Option<String> = tx
            .query_row(
                "SELECT packet FROM events WHERE room=? AND id=?",
                params![m.room, m.id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(prev) = prior {
            if prev != raw {
                return Err("event conflict".into());
            }
            if delivered {
                tx.execute(
                    "UPDATE events SET delivered=1 WHERE room=? AND id=?",
                    params![m.room, m.id],
                )?;
            }
        } else {
            tx.execute(
                "INSERT INTO events(room,id,author,packet,delivered,reply_to) VALUES(?,?,?,?,?,?)",
                params![m.room, m.id, m.author, raw, delivered, m.reply_to],
            )?;
            if m.kind == "ask_status" {
                let recipient = Self::recipient(tx, m)?;
                tx.execute(
                    "INSERT INTO private_receipts(seq,recipient) VALUES(?,?)",
                    params![tx.last_insert_rowid(), recipient],
                )?;
            }
        }
        Ok(())
    }
    fn validate_post(
        tx: &Transaction<'_>,
        signed: &Signed,
        room: &str,
        peer: &str,
    ) -> Fallible<()> {
        let m = &signed.message;
        if m.author != peer || !signed.verify(room) || m.at > now() + 300 {
            return Err("invalid signed post".into());
        }
        if let Some(t) = &m.target {
            tx.query_row(
                "SELECT 1 FROM members WHERE room=? AND device=? AND state='open' AND guest=0",
                params![room, t],
                |_| Ok(()),
            )?;
        }
        if m.reply_to.is_some() {
            let recipient = Self::recipient(tx, m)?;
            // Membership is authority, not the historical existence of a question.
            tx.query_row(
                "SELECT 1 FROM members WHERE room=? AND device=? AND state='open'",
                params![room, recipient],
                |_| Ok(()),
            )?;
        }
        Ok(())
    }
    fn roster(db: &Connection, room: &str, me: &str, kind: &str) -> Fallible<Vec<Member>> {
        let mut st = db.prepare(
            "SELECT device,name,guest,seen FROM members WHERE room=? AND state=? ORDER BY rowid",
        )?;
        let rows = st.query_map(params![room, kind], |r| {
            let id: String = r.get(0)?;
            let seen: u64 = r.get(3)?;
            Ok(Member {
                online: id == me || now().saturating_sub(seen) < 20,
                id,
                name: r.get(1)?,
                guest: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn accept(&mut self, peer: &str, r: Request) -> Fallible<Response> {
        let room = &r.room;
        if !valid_id(room, 32)
            || !valid_name(&r.name)
            || peer == self.me
            || key(peer).is_none()
            || r.after > i64::MAX as u64
        {
            return Ok(Response::Declined);
        }
        // The host enforces the end by its own clock, whatever a member's
        // clock or copy of the end time says.
        self.expire()?;
        let tx = self.db.transaction()?;
        let meta: Option<(String, String, Option<u64>)> = tx
            .query_row(
                "SELECT name,state,ends FROM rooms WHERE id=? AND host=?",
                params![room, self.me],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let (name, ends) = match meta {
            Some((_, state, _)) if state == "ended" => return Ok(Response::Ended),
            Some((_, _, Some(ends))) if ends <= now() => return Ok(Response::Ended),
            Some((name, state, ends)) if state == "open" => (name, ends),
            _ => return Ok(Response::Declined),
        };
        let existing = tx
            .query_row(
                "SELECT state,first_seq,guest FROM members WHERE room=? AND device=?",
                params![room, peer],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, u64>(1)?,
                        row.get::<_, bool>(2)?,
                    ))
                },
            )
            .optional()?;
        if r.leave {
            if r.post.is_some() || existing.as_ref().is_none_or(|(_, _, g)| *g != r.guest) {
                return Ok(Response::Declined);
            }
            tx.execute(
                "UPDATE members SET state='removed' WHERE room=? AND device=? AND state IN ('open','pending')",
                params![room, peer],
            )?;
            tx.commit()?;
            return Ok(Response::Removed);
        }
        let Some((state, first, guest)) = existing else {
            let Some(token) = r.nonce.as_ref().filter(|s| valid_id(s, 64)) else {
                return Ok(Response::Declined);
            };
            let count: u64 = tx.query_row(
                "SELECT COUNT(*) FROM members WHERE room=? AND state IN ('open','pending')",
                [room],
                |row| row.get(0),
            )?;
            if count >= MAX_MEMBERS as u64
                || tx.execute(
                    "DELETE FROM invites WHERE room=? AND proof=?",
                    params![room, &Sha256::digest(token.as_bytes())[..]],
                )? != 1
            {
                return Ok(Response::Declined);
            }
            tx.execute(
                "INSERT INTO members VALUES(?,?,?,?,?,'pending',0)",
                params![room, peer, r.name, r.guest, now()],
            )?;
            tx.commit()?;
            return Ok(Response::Pending);
        };
        if guest != r.guest {
            return Ok(Response::Declined);
        }
        match state.as_str() {
            "pending" => return Ok(Response::Pending),
            "removed" => return Ok(Response::Removed),
            "open" => {}
            _ => return Ok(Response::Declined),
        }
        tx.execute(
            "UPDATE members SET name=?,seen=? WHERE room=? AND device=?",
            params![r.name, now(), room, peer],
        )?;
        let accepted = if let Some(event) = r.post {
            if event.message.name != r.name || guest && event.message.kind != "human" {
                return Err("identity mismatch".into());
            }
            if Self::validate_post(&tx, &event, room, peer).is_err() {
                return Ok(Response::Rejected {
                    id: event.message.id,
                });
            }
            // A terminal response may be retried by ID but cannot be replaced.
            if event.message.reply_to.is_some()
                && tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM events WHERE room=? AND reply_to=? AND id!=?)",
                    params![room, event.message.reply_to, event.message.id],
                    |row| row.get::<_, bool>(0),
                )?
            {
                return Ok(Response::Rejected {
                    id: event.message.id,
                });
            }
            Self::insert(&tx, &event, true)?;
            Some(event.message.id)
        } else {
            None
        };
        let members = Self::roster(&tx, room, &self.me, "open")?;
        let events = {
            let mut stmt = tx.prepare(
                "SELECT seq,packet FROM events WHERE room=? AND seq>?
                 AND NOT EXISTS(SELECT 1 FROM private_receipts WHERE seq=events.seq AND recipient!=?)
                 ORDER BY seq LIMIT ?",
            )?;
            let rows = stmt.query_map(params![room, r.after.max(first), peer, PAGE], |row| {
                Ok((row.get::<_, u64>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut events = Vec::new();
            for row in rows {
                let (n, raw) = row?;
                events.push((n, serde_json::from_str(&raw)?));
            }
            events
        };
        tx.commit()?;
        Ok(Response::Open {
            name,
            members,
            events,
            accepted,
            ends,
        })
    }
    fn summary(&self, room: &str) -> Fallible<Value> {
        let (name, host, mut state, seen, ends): (String, String, String, u64, Option<u64>) =
            self.db.query_row(
                "SELECT name,host,state,seen,ends FROM rooms WHERE id=?",
                [room],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )?;
        let owner = host == self.me;
        if !owner && matches!(state.as_str(), "open" | "pending") && now().saturating_sub(seen) > 20
        {
            state = "offline".to_string();
        }
        let mut members = Vec::new();
        for m in Self::roster(&self.db, room, &self.me, "open")? {
            let mut row = serde_json::to_value(&m)?;
            row["mine"] = json!(m.id == self.me);
            members.push(row);
        }
        let pending = if owner {
            Self::roster(&self.db, room, &self.me, "pending")?
        } else {
            Vec::new()
        };
        Ok(
            json!({"id":room,"name":name,"owner":owner,"state":state,"ends":ends,"mine":self.me,"members":members,"pending":pending}),
        )
    }
    pub fn local(&mut self, req: &Value, relay: u8) -> Fallible<Value> {
        let op = req["op"].as_str().ok_or("operation")?;
        let room = req["room"].as_str().unwrap_or("local");
        self.expire()?;
        if let Some(name) = req["local_name"].as_str().filter(|s| valid_name(s))
            && name != self.name
        {
            self.db.execute(
                "UPDATE members SET name=? WHERE device=?",
                params![name, self.me],
            )?;
            self.name = name.to_owned();
        }
        match op {
            "rooms" => {
                let mut st = self.db.prepare("SELECT id FROM rooms ORDER BY rowid")?;
                let mut rows = Vec::new();
                for id in st.query_map([], |r| r.get::<_, String>(0))? {
                    rows.push(self.summary(&id?)?);
                }
                Ok(json!(rows))
            }
            "members" => self.summary(room),
            "invite" => {
                let tx = self.db.transaction()?;
                let id = if room == "local" {
                    let id = hex(&random::<16>()?);
                    let name = req["name"].as_str().unwrap_or("Team");
                    if !valid_name(name) {
                        return Err("invalid room name".into());
                    }
                    let ends = lifetime(&req["ends"])?.map(|d| now() + d);
                    tx.execute(
                        "INSERT INTO rooms(id,name,host,relay,state,ends) VALUES(?,?,?,?,'open',?)",
                        params![id, name, self.me, relay, ends],
                    )?;
                    tx.execute(
                        "INSERT INTO members VALUES(?,?,?,0,?,'open',0)",
                        params![id, self.me, self.name, now()],
                    )?;
                    id
                } else {
                    // An existing room changes its end only through room_extend.
                    if !req["ends"].is_null() {
                        return Err("lifetime is set at creation".into());
                    }
                    tx.query_row(
                        "SELECT 1 FROM rooms WHERE id=? AND host=? AND state='open'",
                        params![room, self.me],
                        |_| Ok(()),
                    )?;
                    room.to_owned()
                };
                let nonce = hex(&random::<32>()?);
                tx.execute(
                    "INSERT OR REPLACE INTO invites(room,proof) VALUES(?,?)",
                    params![id, &Sha256::digest(nonce.as_bytes())[..]],
                )?;
                tx.commit()?;
                let link = Invite {
                    room: id.clone(),
                    host: self.me.clone(),
                    nonce,
                    relay,
                }
                .link();
                Ok(json!({"room":id,"id":id,"link":link}))
            }
            "join" => {
                let invite =
                    Invite::parse(req["link"].as_str().unwrap_or("")).ok_or("invalid invite")?;
                if invite.host == self.me {
                    return Err("self join".into());
                }
                let id = &invite.room;
                self.db.execute("INSERT INTO rooms(id,name,host,relay,state,nonce,seen) VALUES(?,'Joining…',?,?,'pending',?,?)",params![id,invite.host,invite.relay,invite.nonce,now()])?;
                Ok(json!({"room":id,"id":id,"state":"pending"}))
            }
            "approve" | "decline" | "remove" => {
                let peer = req["member"].as_str().ok_or("member")?;
                if peer == self.me {
                    return Err("owner".into());
                }
                let state = match op {
                    "approve" => "open",
                    "decline" => "declined",
                    _ => "removed",
                };
                let from = if op == "remove" { "open" } else { "pending" };
                let changed=self.db.execute("UPDATE members SET state=?,first_seq=(SELECT COALESCE(MAX(seq),0) FROM events WHERE room=?) WHERE room=? AND device=? AND state=? AND EXISTS(SELECT 1 FROM rooms WHERE id=? AND host=?)",params![state,room,room,peer,from,room,self.me])?;
                if changed != 1 {
                    return Err("not pending".into());
                }
                Ok(json!({"room":room,"member":peer,"state":state}))
            }
            "send" => {
                let tx = self.db.transaction()?;
                let host: String = tx.query_row(
                    "SELECT host FROM rooms WHERE id=? AND state='open' AND (ends IS NULL OR ends>?)",
                    params![room, now()],
                    |r| r.get(0),
                )?;
                let delivered = host == self.me;
                let msg = Message {
                    room: room.into(),
                    id: hex(&random::<16>()?),
                    name: self.name.clone(),
                    author: self.me.clone(),
                    text: req["text"].as_str().ok_or("text")?.to_owned(),
                    at: now(),
                    kind: req["kind"].as_str().unwrap_or("human").to_owned(),
                    target: req["target"].as_str().map(str::to_owned),
                    reply_to: req["reply_to"].as_str().map(str::to_owned),
                };
                let signed = msg.sign(&self.key).ok_or("invalid message")?;
                Self::validate_post(&tx, &signed, room, &self.me)?;
                if signed.message.kind == "ask_status" {
                    // A restart between durable enqueue and updating the local
                    // request record must not duplicate a terminal receipt.
                    let previous: Option<String> = tx
                        .query_row(
                            "SELECT packet FROM events WHERE room=? AND reply_to=? AND author=?",
                            params![room, signed.message.reply_to, self.me],
                            |r| r.get(0),
                        )
                        .optional()?;
                    if let Some(raw) = previous {
                        let event: Signed = serde_json::from_str(&raw)?;
                        if event.message.kind != "ask_status"
                            || event.message.text != signed.message.text
                        {
                            return Err("conflicting receipt".into());
                        }
                        return wire_value(&event, &self.me, delivered);
                    }
                }
                Self::insert(&tx, &signed, delivered)?;
                tx.commit()?;
                wire_value(&signed, &self.me, delivered)
            }
            "room_rename" => {
                let name = req["name"]
                    .as_str()
                    .filter(|n| valid_name(n))
                    .ok_or("invalid room name")?;
                let changed = self.db.execute(
                    "UPDATE rooms SET name=? WHERE id=? AND host=? AND state='open'",
                    params![name, room, self.me],
                )?;
                if changed != 1 {
                    return Err("not host".into());
                }
                self.summary(room)
            }
            "room_extend" => {
                // Expired rooms were already ended by expire() above, so an
                // extension can only apply before the end passes.
                let by = lifetime(&req["ends"])?;
                if req["ends"].is_null() {
                    return Err("lifetime required".into());
                }
                let current: Option<u64> = self.db.query_row(
                    "SELECT ends FROM rooms WHERE id=? AND host=? AND state='open'",
                    params![room, self.me],
                    |r| r.get(0),
                )?;
                // A room with no end gets one counted from now; otherwise the
                // preset extends the current end.
                let ends = by.map(|d| current.unwrap_or_else(now).saturating_add(d));
                self.db.execute(
                    "UPDATE rooms SET ends=? WHERE id=? AND host=? AND state='open' AND ends IS ?",
                    params![ends, room, self.me, current],
                )?;
                self.summary(room)
            }
            "room_end" => {
                let tx = self.db.transaction()?;
                tx.query_row(
                    "SELECT 1 FROM rooms WHERE id=? AND host=? AND state='open'",
                    params![room, self.me],
                    |_| Ok(()),
                )?;
                Self::purge(&tx, room, "ended")?;
                tx.execute("UPDATE rooms SET ends=? WHERE id=?", params![now(), room])?;
                tx.commit()?;
                self.summary(room)
            }
            "room_leave" => {
                let tx = self.db.transaction()?;
                let state: String = tx.query_row(
                    "SELECT state FROM rooms WHERE id=? AND host!=?",
                    params![room, self.me],
                    |r| r.get(0),
                )?;
                // An admitted or waiting member tells the host. A room that
                // already refused or removed us only drops what it kept.
                let next = match state.as_str() {
                    "open" | "pending" => "leaving",
                    "declined" | "removed" => "left",
                    _ => return Err("not a member".into()),
                };
                Self::purge(&tx, room, next)?;
                tx.execute("UPDATE rooms SET seen=? WHERE id=?", params![now(), room])?;
                tx.commit()?;
                self.summary(room)
            }
            // Owner daemon lookup only. This operation is not exposed over IPC.
            "targeted_asks" => {
                let from = req["from"].as_u64().ok_or("invalid start")?;
                let through = req["through"].as_u64().ok_or("invalid end")?;
                let mut stmt = self.db.prepare(
                    "SELECT e.packet FROM events e
                     JOIN members m ON m.room=e.room AND m.device=e.author AND m.state='open'
                     JOIN rooms r ON r.id=e.room AND r.state='open'
                     WHERE e.room=? AND e.author!=? AND e.delivered=1 AND e.reply_to IS NULL
                     AND json_extract(e.packet,'$.message.kind')='human'
                     AND json_extract(e.packet,'$.message.target') IS NOT NULL
                     AND json_extract(e.packet,'$.message.target')=?
                     AND json_extract(e.packet,'$.message.at') BETWEEN ? AND ?
                     ORDER BY e.seq DESC LIMIT 128",
                )?;
                let mut values = Vec::new();
                for raw in stmt
                    .query_map(params![room, self.me, self.me, from, through], |row| {
                        row.get::<_, String>(0)
                    })?
                {
                    values.push(wire_value(&serde_json::from_str(&raw?)?, &self.me, true)?);
                }
                values.reverse();
                Ok(json!(values))
            }
            "tail" => {
                let limit = req["limit"].as_u64().unwrap_or(50).clamp(1, 200);
                let mut stmt = self.db.prepare(
                    "SELECT packet,delivered FROM events WHERE room=?
                     AND NOT EXISTS(SELECT 1 FROM private_receipts WHERE seq=events.seq AND recipient!=?)
                     ORDER BY seq DESC LIMIT ?",
                )?;
                let mut values = Vec::new();
                for row in stmt.query_map(params![room, self.me, limit], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                })? {
                    let (raw, delivered) = row?;
                    let mut value =
                        wire_value(&serde_json::from_str(&raw)?, &self.me, delivered == 1)?;
                    if delivered < 0 {
                        value["failed"] = json!(true);
                    }
                    values.push(value);
                }
                values.reverse();
                Ok(json!(values))
            }
            _ => Err("unsupported operation".into()),
        }
    }
}
