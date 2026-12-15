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
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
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
        CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);
        CREATE INDEX IF NOT EXISTS by_room ON events(room,seq);
        CREATE INDEX IF NOT EXISTS by_ask_target ON events(
            room,json_extract(packet,'$.message.target'),json_extract(packet,'$.message.at'),seq
        ) WHERE delivered=1 AND reply_to IS NULL
            AND json_extract(packet,'$.message.kind')='human'
            AND json_extract(packet,'$.message.target') IS NOT NULL;
        ")?;
        // Added with self-hosted relays: a joined room remembers the host's
        // own relay list from its invite. NULL means the built-in relays.
        let has_relays: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('rooms') WHERE name='relays')",
            [],
            |r| r.get(0),
        )?;
        if !has_relays {
            db.execute_batch("ALTER TABLE rooms ADD COLUMN relays TEXT")?;
        }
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

    /// Each joined room with the relays to try for it, in order.
    pub fn remote_rooms(&self) -> Fallible<Vec<(String, String, Vec<String>)>> {
        let mut st = self.db.prepare(
            "SELECT id,host,relay,relays FROM rooms WHERE host!=? AND state IN ('pending','open')",
        )?;
        let rows = st.query_map([&self.me], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, u8>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, host, relay, relays) = row?;
            // Stored from a validated invite; re-check rather than trust disk.
            let custom: Option<Vec<String>> = match relays {
                Some(raw) => match serde_json::from_str::<Vec<String>>(&raw) {
                    Ok(list) if valid_relays(&list) => Some(list),
                    _ => continue,
                },
                None => None,
            };
            out.push((id, host, relay_order(custom.as_deref(), relay)));
        }
        Ok(out)
    }
    /// The owner's own relays; empty means the built-in relays.
    pub fn relays(&self) -> Fallible<Vec<String>> {
        Self::stored_relays(&self.db)
    }
    fn stored_relays(db: &Connection) -> Fallible<Vec<String>> {
        let raw: Option<String> = db
            .query_row("SELECT value FROM settings WHERE key='relays'", [], |r| {
                r.get(0)
            })
            .optional()?;
        let list: Vec<String> = match raw {
            Some(raw) => serde_json::from_str(&raw)?,
            None => Vec::new(),
        };
        if !list.is_empty() && !valid_relays(&list) {
            return Err("invalid stored relays".into());
        }
        Ok(list)
    }
    /// Relay-only is on unless the owner turned it off: rooms have never
    /// published direct addresses, so upgrading must not start doing so.
    pub fn relay_only(&self) -> Fallible<bool> {
        let raw: Option<String> = self
            .db
            .query_row(
                "SELECT value FROM settings WHERE key='relay_only'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw.as_deref() != Some("0"))
    }
    fn network_settings(&self) -> Fallible<Value> {
        let relays = self.relays()?;
        let active: Vec<String> = if relays.is_empty() {
            RELAYS.iter().map(|s| s.to_string()).collect()
        } else {
            relays.clone()
        };
        Ok(
            json!({"relays":relays,"custom":!relays.is_empty(),"active":active,"relay_only":self.relay_only()?}),
        )
    }
    fn set_relays(&mut self, req: &Value) -> Fallible<Value> {
        let keys = ["add", "remove", "relays", "relay_only"];
        let given: Vec<&str> = keys.into_iter().filter(|k| req.get(*k).is_some()).collect();
        if given.len() != 1 {
            return Err("exactly one change".into());
        }
        let mut list = self.relays()?;
        match given[0] {
            "relay_only" => {
                let on = req["relay_only"].as_bool().ok_or("relay_only")?;
                self.db.execute(
                    "INSERT OR REPLACE INTO settings(key,value) VALUES('relay_only',?)",
                    [if on { "1" } else { "0" }],
                )?;
                return self.network_settings();
            }
            "add" => {
                let url = req["add"]
                    .as_str()
                    .and_then(normalize_relay)
                    .ok_or("invalid relay")?;
                if list.contains(&url) {
                    return Err("duplicate relay".into());
                }
                list.push(url);
            }
            "remove" => {
                let url = req["remove"]
                    .as_str()
                    .and_then(normalize_relay)
                    .ok_or("invalid relay")?;
                let before = list.len();
                list.retain(|u| u != &url);
                if list.len() == before {
                    return Err("unknown relay".into());
                }
            }
            _ => {
                let items = req["relays"].as_array().ok_or("relays")?;
                if items.len() > MAX_RELAYS {
                    return Err("too many relays".into());
                }
                list = items
                    .iter()
                    .map(|v| v.as_str().and_then(normalize_relay))
                    .collect::<Option<_>>()
                    .ok_or("invalid relay")?;
            }
        }
        if !list.is_empty() && !valid_relays(&list) {
            return Err("invalid relays".into());
        }
        self.db.execute(
            "INSERT OR REPLACE INTO settings(key,value) VALUES('relays',?)",
            [serde_json::to_string(&list)?],
        )?;
        self.network_settings()
    }
    pub fn sync_request(&self, room: &str) -> Fallible<Request> {
        let (nonce, after): (Option<String>, u64) = self.db.query_row(
            "SELECT nonce,cursor FROM rooms WHERE id=? AND state IN ('pending','open')",
            [room],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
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
        })
    }
    pub fn sync_apply(&mut self, host: &str, req: &Request, reply: Response) -> Fallible<()> {
        let room = &req.room;
        if !reply.verify(room, host, &self.me, req.after) {
            return Err("invalid host response".into());
        }
        let tx = self.db.transaction()?;
        let updated=tx.execute("UPDATE rooms SET seen=? WHERE id=? AND host=? AND cursor=? AND state IN ('open','pending')",params![now(),room,host,req.after])?;
        if updated != 1 {
            return Err("stale".into());
        }
        match reply {
            Response::Pending => {}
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
            } => {
                tx.execute(
                    "UPDATE rooms SET state='open',name=?,nonce=NULL WHERE id=?",
                    params![name, room],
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
        let tx = self.db.transaction()?;
        let meta: Option<String> = tx
            .query_row(
                "SELECT name FROM rooms WHERE id=? AND host=? AND state='open'",
                params![room, self.me],
                |row| row.get(0),
            )
            .optional()?;
        let Some(name) = meta else {
            return Ok(Response::Declined);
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
        })
    }
    fn summary(&self, room: &str) -> Fallible<Value> {
        let (name, host, mut state, seen): (String, String, String, u64) = self.db.query_row(
            "SELECT name,host,state,seen FROM rooms WHERE id=?",
            [room],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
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
            json!({"id":room,"name":name,"owner":owner,"state":state,"mine":self.me,"members":members,"pending":pending}),
        )
    }
    pub fn local(&mut self, req: &Value, relay: u8) -> Fallible<Value> {
        let op = req["op"].as_str().ok_or("operation")?;
        let room = req["room"].as_str().unwrap_or("local");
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
            "relays" => self.network_settings(),
            "relays_set" => self.set_relays(req),
            "invite" => {
                let tx = self.db.transaction()?;
                let id = if room == "local" {
                    let id = hex(&random::<16>()?);
                    let name = req["name"].as_str().unwrap_or("Team");
                    if !valid_name(name) {
                        return Err("invalid room name".into());
                    }
                    tx.execute(
                        "INSERT INTO rooms(id,name,host,relay,state) VALUES(?,?,?,?,'open')",
                        params![id, name, self.me, relay],
                    )?;
                    tx.execute(
                        "INSERT INTO members VALUES(?,?,?,0,?,'open',0)",
                        params![id, self.me, self.name, now()],
                    )?;
                    id
                } else {
                    tx.query_row(
                        "SELECT 1 FROM rooms WHERE id=? AND host=?",
                        params![room, self.me],
                        |_| Ok(()),
                    )?;
                    room.to_owned()
                };
                let nonce = hex(&random::<32>()?);
                let own = Self::stored_relays(&tx)?;
                let relays = (!own.is_empty()).then_some(own);
                // The index names the current home relay in whichever list
                // the invite carries; it may lag a settings change by a tick.
                let len = relays.as_ref().map_or(RELAYS.len(), Vec::len);
                let relay = if usize::from(relay) < len { relay } else { 0 };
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
                    relays,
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
                let relays = invite
                    .relays
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()?;
                self.db.execute("INSERT INTO rooms(id,name,host,relay,state,nonce,seen,relays) VALUES(?,'Joining…',?,?,'pending',?,?,?)",params![id,invite.host,invite.relay,invite.nonce,now(),relays])?;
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
                    "SELECT host FROM rooms WHERE id=? AND state='open'",
                    [room],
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
