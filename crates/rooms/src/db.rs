use crate::*;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) const NEEDS_UPDATE: &str = "invite needs update";
/// Unused invite links kept per room. Older ones stop working past this.
pub(crate) const MAX_OPEN_INVITES: i64 = 32;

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
pub(crate) fn now() -> u64 {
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
/// A refusal with a stable, user-facing error code (lowercase and `_`).
#[derive(Debug)]
pub(crate) struct Refused(pub &'static str);
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Refused {}
fn refuse<T>(code: &'static str) -> Fallible<T> {
    Err(Box::new(Refused(code)))
}
fn wire_value(s: &Signed, id: &str, delivered: bool) -> Fallible<Value> {
    let mut msg = serde_json::to_value(&s.message)?;
    msg["channel"] = json!(s.message.channel_id());
    msg["mine"] = json!(s.message.author == id);
    msg["delivered"] = json!(delivered);
    Ok(msg)
}
/// Newest Pigeon release and protocol an authenticated peer announced.
pub type Seen = (String, u32, u64);
fn ahead(app: &str, protocol: u32, of: (&str, u32)) -> bool {
    newer_app(app, of.0) == Some(true) || app == of.0 && protocol > of.1
}
pub struct State {
    pub db: Connection,
    pub me: String,
    pub key: SigningKey,
    pub name: String,
    pub newest: Option<Seen>,
    /// Where the device seed lives, for logs.
    pub key_store: &'static str,
    /// This device's home relay index, shared with the host for peers.
    pub relay: u8,
}
/// Seconds without a host reply before a member counts the host as away.
const AWAY: u64 = 20;
/// How long a host reuses a roster signature when membership is unchanged.
const REISSUE: u64 = 60;
impl State {
    /// Open `home/teams.sqlite`. `adopt` moves the device seed into the OS
    /// secret store from `open_store` when one works; an existing keychain
    /// reference is honoured either way.
    pub fn open(
        home: &Path,
        name: &str,
        adopt: bool,
        open_store: crate::keys::OpenStore,
    ) -> Fallible<Self> {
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
        Self::load(db, name, adopt, open_store)
    }

    /// Database-only state, for tests and in-memory peers.
    #[cfg(test)]
    pub fn initialize(db: Connection, name: &str) -> Fallible<Self> {
        Self::load(db, name, false, &|| {
            Err(pigeon_keychain::Error::Unavailable("tests".into()))
        })
    }

    fn load(
        mut db: Connection,
        name: &str,
        adopt: bool,
        open_store: crate::keys::OpenStore,
    ) -> Fallible<Self> {
        // Read cursors are private to this device. A database from before they
        // existed starts with everything read rather than its whole history unread.
        let had_reads = db
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name='reads'",
                [],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        let had_rooms = db
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name='rooms'",
                [],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        db.execute_batch("
        PRAGMA trusted_schema=OFF;
        PRAGMA secure_delete=ON;
        PRAGMA synchronous=FULL;
        CREATE TABLE IF NOT EXISTS identity(id INTEGER PRIMARY KEY CHECK(id=1),seed BLOB NOT NULL);
        CREATE TABLE IF NOT EXISTS rooms(id TEXT PRIMARY KEY,name TEXT NOT NULL,host TEXT NOT NULL,relay INTEGER NOT NULL,state TEXT NOT NULL,nonce TEXT,cursor INTEGER NOT NULL DEFAULT 0,seen INTEGER NOT NULL DEFAULT 0);
        CREATE TABLE IF NOT EXISTS members(room TEXT,device TEXT,name TEXT NOT NULL,guest INTEGER NOT NULL,seen INTEGER NOT NULL,state TEXT NOT NULL,first_seq INTEGER NOT NULL DEFAULT 0,PRIMARY KEY(room,device));
        CREATE TABLE IF NOT EXISTS invite_tokens(room TEXT NOT NULL,proof BLOB NOT NULL,expires INTEGER NOT NULL,PRIMARY KEY(room,proof));
        CREATE TABLE IF NOT EXISTS events(seq INTEGER PRIMARY KEY AUTOINCREMENT,room TEXT,id TEXT,author TEXT,packet TEXT NOT NULL,delivered INTEGER NOT NULL,reply_to TEXT,UNIQUE(room,id));
        CREATE TABLE IF NOT EXISTS private_receipts(seq INTEGER PRIMARY KEY,recipient TEXT NOT NULL);
        ")?;
        Self::migrate_replies(&db)?;
        db.execute_batch(
            "
        CREATE TABLE IF NOT EXISTS compat(room TEXT NOT NULL,device TEXT NOT NULL,problem TEXT NOT NULL,at INTEGER NOT NULL,PRIMARY KEY(room,device));
        CREATE TABLE IF NOT EXISTS newest_peer(id INTEGER PRIMARY KEY CHECK(id=1),app TEXT NOT NULL,protocol INTEGER NOT NULL,at INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS rosters(room TEXT PRIMARY KEY,packet TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS seats(room TEXT,device TEXT,relay INTEGER NOT NULL,PRIMARY KEY(room,device));
        CREATE TABLE IF NOT EXISTS peer_acks(room TEXT,id TEXT,peer TEXT,ok INTEGER NOT NULL,PRIMARY KEY(room,id,peer));
        CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY,value TEXT NOT NULL);
        CREATE INDEX IF NOT EXISTS by_room ON events(room,seq);
        CREATE INDEX IF NOT EXISTS by_reply ON events(room,reply_to) WHERE reply_to IS NOT NULL;
        CREATE UNIQUE INDEX IF NOT EXISTS one_answer ON events(room,reply_to)
            WHERE json_extract(packet,'$.message.kind') IN ('pigeon','ask_status');
        CREATE TABLE IF NOT EXISTS channel_lists(room TEXT PRIMARY KEY,version INTEGER NOT NULL,packet TEXT NOT NULL);
        CREATE INDEX IF NOT EXISTS by_channel ON events(
            room,COALESCE(json_extract(packet,'$.message.channel'),room),seq
        );
        CREATE INDEX IF NOT EXISTS by_ask_target ON events(
            room,json_extract(packet,'$.message.target'),json_extract(packet,'$.message.at'),seq
        ) WHERE delivered=1 AND reply_to IS NULL
            AND json_extract(packet,'$.message.kind')='human'
            AND json_extract(packet,'$.message.target') IS NOT NULL;
        CREATE TABLE IF NOT EXISTS reads(room TEXT PRIMARY KEY,seq INTEGER NOT NULL);
        CREATE TABLE IF NOT EXISTS boards(room TEXT NOT NULL,author TEXT NOT NULL,seq INTEGER NOT NULL,packet TEXT NOT NULL,PRIMARY KEY(room,author));
        CREATE TABLE IF NOT EXISTS board_out(room TEXT PRIMARY KEY,packet TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS presence(room TEXT NOT NULL,device TEXT NOT NULL,packet TEXT NOT NULL,PRIMARY KEY(room,device));
        ",
        )?;
        Self::migrate(&mut db)?;
        Self::migrate_lifetime(&db)?;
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
        // Added with team boards: the room protocol the pinned host last
        // announced. Boards go only to a host on BOARD_PROTOCOL or later.
        let has_host_protocol: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('rooms') WHERE name='host_protocol')",
            [],
            |r| r.get(0),
        )?;
        if !has_host_protocol {
            db.execute_batch("ALTER TABLE rooms ADD COLUMN host_protocol INTEGER")?;
        }
        if had_rooms && !had_reads {
            db.execute(
                "INSERT OR IGNORE INTO reads(room,seq) SELECT id,COALESCE((SELECT MAX(seq) FROM events WHERE room=rooms.id),0) FROM rooms",
                [],
            )?;
        }
        db.execute_batch(crate::keys::SCHEMA)?;
        let loaded = crate::keys::load(&db, adopt, open_store)?;
        let seed = loaded.seed;
        let key = SigningKey::from_bytes(&seed);
        let me = hex(&key.verifying_key().to_bytes());
        let newest = db
            .query_row(
                "SELECT app,protocol,at FROM newest_peer WHERE id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        Ok(Self {
            db,
            me,
            key,
            name: name.to_owned(),
            newest,
            key_store: loaded.store,
            relay: 0,
        })
    }

    /// The newest release seen from a peer, if it is ahead of this build.
    pub fn update_hint(&self) -> Option<Value> {
        let (app, protocol, at) = self.newest.as_ref()?;
        ahead(app, *protocol, (APP_VERSION, PROTOCOL))
            .then(|| json!({"app":app,"protocol":protocol,"seen":at}))
    }
    /// Record an authenticated peer's announced release when it is newer
    /// than both this build and anything recorded before. Malformed or
    /// missing strings are ignored. Returns the value to keep after commit.
    fn saw(
        db: &Connection,
        newest: &Option<Seen>,
        app: Option<&str>,
        protocol: Option<u32>,
    ) -> Fallible<Option<Seen>> {
        let (Some(app), Some(protocol)) = (app.filter(|a| valid_app(a)), protocol) else {
            return Ok(None);
        };
        let floor = newest
            .as_ref()
            .map_or((APP_VERSION, PROTOCOL), |(a, p, _)| (a.as_str(), *p));
        if !ahead(app, protocol, floor) || !ahead(app, protocol, (APP_VERSION, PROTOCOL)) {
            return Ok(None);
        }
        let at = now();
        db.execute(
            "INSERT OR REPLACE INTO newest_peer(id,app,protocol,at) VALUES(1,?,?,?)",
            params![app, protocol, at],
        )?;
        Ok(Some((app.to_owned(), protocol, at)))
    }
    /// Host side: a member of a room this device hosts connected with a
    /// protocol we no longer serve. Strangers leave no trace.
    pub fn mark_outdated(&self, peer: &str, room: &str) -> Fallible<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO compat(room,device,problem,at) SELECT ?1,?2,'outdated',?3
             WHERE EXISTS(SELECT 1 FROM members m JOIN rooms r ON r.id=m.room
             WHERE m.room=?1 AND m.device=?2 AND m.state IN ('open','pending') AND r.host=?4)",
            params![room, peer, now(), self.me],
        )?;
        Ok(())
    }
    /// Joiner side: the pinned host only speaks an older room protocol.
    pub fn host_outdated(&self, room: &str, host: &str) -> Fallible<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO compat(room,device,problem,at) SELECT ?1,?2,'host_outdated',?3
             WHERE EXISTS(SELECT 1 FROM rooms WHERE id=?1 AND host=?2 AND host!=?4)",
            params![room, host, now(), self.me],
        )?;
        Ok(())
    }
    /// Databases made before invites expired have no deadline column. Give
    /// each outstanding invite the default lifetime from the upgrade, so a
    /// link already handed out keeps working for a day and then stops.
    /// Earlier versions also kept one outstanding link per room, so a second
    /// invite silently voided the first; carry those links over once.
    fn migrate(db: &mut Connection) -> Fallible<()> {
        let tx = db.transaction()?;
        let legacy = tx
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name='invites'",
                [],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if legacy {
            let has_expiry: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('invites') WHERE name='expires')",
                [],
                |r| r.get(0),
            )?;
            if has_expiry {
                tx.execute(
                    "INSERT OR IGNORE INTO invite_tokens(room,proof,expires) SELECT room,proof,expires FROM invites",
                    [],
                )?;
            } else {
                tx.execute(
                    "INSERT OR IGNORE INTO invite_tokens(room,proof,expires) SELECT room,proof,? FROM invites",
                    [now() + INVITE_DEFAULT_SECS],
                )?;
            }
            tx.execute_batch("DROP TABLE invites")?;
        }
        tx.commit()?;
        Ok(())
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
        db.execute("DELETE FROM invite_tokens WHERE room=?", [room])?;
        // Direct delivery, read cursors and version notes go with the room.
        for table in [
            "rosters",
            "seats",
            "peer_acks",
            "compat",
            "reads",
            "boards",
            "board_out",
            "presence",
        ] {
            db.execute(&format!("DELETE FROM {table} WHERE room=?"), [room])?;
        }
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
    /// Older databases allowed one event of any kind per reply_to. Human
    /// replies may now share a parent, so rebuild the table without that
    /// constraint. Sequence numbers are cursors and receipt keys: keep them.
    fn migrate_replies(db: &Connection) -> Fallible<()> {
        let schema: String = db.query_row(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name='events'",
            [],
            |r| r.get(0),
        )?;
        if !schema.contains("UNIQUE(room,reply_to)") {
            return Ok(());
        }
        db.execute_batch(
            "
        BEGIN IMMEDIATE;
        CREATE TABLE events_replies(seq INTEGER PRIMARY KEY AUTOINCREMENT,room TEXT,id TEXT,author TEXT,packet TEXT NOT NULL,delivered INTEGER NOT NULL,reply_to TEXT,UNIQUE(room,id));
        INSERT INTO events_replies(seq,room,id,author,packet,delivered,reply_to)
            SELECT seq,room,id,author,packet,delivered,reply_to FROM events ORDER BY seq;
        CREATE TEMP TABLE events_sequence AS
            SELECT COALESCE((SELECT MAX(seq) FROM sqlite_sequence WHERE name='events'),0) AS seq;
        DROP TABLE events;
        ALTER TABLE events_replies RENAME TO events;
        DELETE FROM sqlite_sequence WHERE name IN ('events','events_replies');
        INSERT INTO sqlite_sequence(name,seq)
            SELECT 'events',MAX((SELECT seq FROM temp.events_sequence),COALESCE((SELECT MAX(seq) FROM events),0));
        DROP TABLE temp.events_sequence;
        COMMIT;
        ",
        )
        .inspect_err(|_| {
            let _ = db.execute_batch("ROLLBACK");
        })?;
        Ok(())
    }

    /// Each joined room with the relays to try for it, in order.
    pub fn remote_rooms(&self) -> Fallible<Vec<(String, String, Vec<String>)>> {
        let mut st = self.db.prepare(
            "SELECT id,host,relay,relays FROM rooms WHERE host!=? AND state IN ('pending','open','leaving')",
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
            let Some(custom) = Self::room_relays(relays) else {
                continue;
            };
            out.push((id, host, relay_order(custom.as_deref(), relay)));
        }
        Ok(out)
    }
    /// A joined room's own relay list from its invite: `Some(None)` for the
    /// built-ins, `None` when what is on disk fails validation. Stored from a
    /// validated invite; re-checked rather than trusted.
    fn room_relays(raw: Option<String>) -> Option<Option<Vec<String>>> {
        match raw {
            Some(raw) => match serde_json::from_str::<Vec<String>>(&raw) {
                Ok(list) if valid_relays(&list) => Some(Some(list)),
                _ => None,
            },
            None => Some(None),
        }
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
        let (nonce, after, state): (Option<String>, u64, String) = self.db.query_row(
            "SELECT nonce,cursor,state FROM rooms WHERE id=? AND state IN ('pending','open','leaving')",
            [room],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if state == "leaving" {
            return Ok(Request {
                room: room.into(),
                presence: None,
                name: self.name.clone(),
                guest: false,
                nonce: None,
                after: 0,
                post: None,
                protocol: Some(PROTOCOL),
                app: Some(APP_VERSION.into()),
                relay: Some(self.relay),
                leave: true,
                channels: None,
                board: None,
                boards: None,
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
        let channels = Self::stored_channels(&self.db, room)?.map_or(0, |c| c.channels.version);
        let (board, boards) = self.board_request(room)?;
        // One large chat post and one large board may not fit a request
        // together; the board waits for a poll with no chat post.
        let board = board.filter(|_| post.is_none());
        Ok(Request {
            room: room.into(),
            presence: if self.host_protocol(room)? >= PRESENCE_PROTOCOL {
                Some(self.own_presence()?)
            } else {
                None
            },
            name: name.clone(),
            guest: false,
            nonce,
            after,
            post,
            protocol: Some(PROTOCOL),
            app: Some(APP_VERSION.into()),
            relay: Some(self.relay),
            leave: false,
            channels: Some(channels),
            board,
            boards,
        })
    }
    fn host_protocol(&self, room: &str) -> Fallible<u32> {
        Ok(self.db.query_row(
            "SELECT COALESCE(host_protocol,0) FROM rooms WHERE id=?",
            [room],
            |r| r.get(0),
        )?)
    }
    fn own_presence(&self) -> Fallible<Presence> {
        let raw: Option<String> = self
            .db
            .query_row("SELECT value FROM settings WHERE key='presence'", [], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(raw
            .and_then(|s| serde_json::from_str::<Presence>(&s).ok())
            .filter(Presence::valid)
            .unwrap_or(Presence {
                status: String::new(),
                mode: "available".into(),
                working: false,
            }))
    }
    /// The pending own board post and the board cursor, only toward a host
    /// that announced BOARD_PROTOCOL or later. Older hosts get neither.
    fn board_request(&self, room: &str) -> Fallible<(Option<SignedBoard>, Option<u64>)> {
        let host_protocol: Option<u32> =
            self.db
                .query_row("SELECT host_protocol FROM rooms WHERE id=?", [room], |r| {
                    r.get(0)
                })?;
        if host_protocol.is_none_or(|p| p < BOARD_PROTOCOL) {
            return Ok((None, None));
        }
        let post: Option<String> = self
            .db
            .query_row("SELECT packet FROM board_out WHERE room=?", [room], |r| {
                r.get(0)
            })
            .optional()?;
        let cursor: u64 = self.db.query_row(
            "SELECT COALESCE(MAX(seq),0) FROM boards WHERE room=?",
            [room],
            |r| r.get(0),
        )?;
        Ok((
            post.map(|p| serde_json::from_str(&p)).transpose()?,
            Some(cursor),
        ))
    }
    /// Keep a verified post as that author's newest for the room.
    fn store_board(tx: &Connection, seq: u64, post: &SignedBoard) -> Fallible<()> {
        tx.execute(
            "INSERT INTO boards(room,author,seq,packet) VALUES(?,?,?,?)
             ON CONFLICT(room,author) DO UPDATE SET seq=excluded.seq,packet=excluded.packet",
            params![
                post.board.room,
                post.board.author,
                seq,
                serde_json::to_string(post)?
            ],
        )?;
        Ok(())
    }
    /// Host side: store a member's post when it is newer than the one held,
    /// under the room's next board sequence. Anything else is ignored.
    fn host_board(tx: &Connection, peer: &str, post: &SignedBoard) -> Fallible<()> {
        let b = &post.board;
        if b.author != peer || b.at > now().saturating_add(SKEW) || !post.verify(&b.room) {
            return Ok(());
        }
        let held: Option<u64> = tx
            .query_row(
                "SELECT json_extract(packet,'$.board.at') FROM boards WHERE room=? AND author=?",
                params![b.room, b.author],
                |r| r.get(0),
            )
            .optional()?;
        if held.is_some_and(|at| at >= b.at) {
            return Ok(());
        }
        let seq: u64 = tx.query_row(
            "SELECT COALESCE(MAX(seq),0)+1 FROM boards WHERE room=?",
            [&b.room],
            |r| r.get(0),
        )?;
        Self::store_board(tx, seq, post)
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
        let mut newest = None;
        if let Response::UpdateRequired { protocol, app } = &reply {
            tx.execute(
                "INSERT OR REPLACE INTO compat(room,device,problem,at) VALUES(?,?,'update_required',?)",
                params![room, host, now()],
            )?;
            newest = Self::saw(&tx, &self.newest, Some(app), Some(*protocol))?;
            tx.commit()?;
            if newest.is_some() {
                self.newest = newest;
            }
            // Recorded, but nothing more can sync until this build updates.
            return Err("update required".into());
        }
        tx.execute(
            "DELETE FROM compat WHERE room=? AND device=?",
            params![room, host],
        )?;
        match reply {
            Response::UpdateRequired { .. } => unreachable!("handled above"),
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
                tx.execute("DELETE FROM rosters WHERE room=?", [room])?;
                tx.execute("DELETE FROM boards WHERE room=?", [room])?;
                tx.execute("DELETE FROM presence WHERE room=?", [room])?;
                tx.execute("DELETE FROM board_out WHERE room=?", [room])?;
            }
            Response::Open {
                name,
                presence,
                members,
                events,
                accepted,
                protocol,
                app,
                roster,
                ends,
                channels,
                boards,
            } => {
                newest = Self::saw(&tx, &self.newest, app.as_deref(), protocol)?;
                if let Some(p) = protocol {
                    tx.execute(
                        "UPDATE rooms SET host_protocol=? WHERE id=?",
                        params![p, room],
                    )?;
                }
                // Verified above: each post is signed by a listed member.
                for (seq, post) in &boards {
                    Self::store_board(&tx, *seq, post)?;
                    if post.board.author == self.me {
                        tx.execute(
                            "DELETE FROM board_out WHERE room=?
                             AND json_extract(packet,'$.board.at')<=?",
                            params![room, post.board.at],
                        )?;
                    }
                }
                // Verified above as signed by the pinned host. Never go back
                // to an older version.
                if let Some(list) = channels {
                    let held = Self::stored_channels(&tx, room)?.map_or(0, |c| c.channels.version);
                    if list.channels.version > held {
                        Self::store_channels(&tx, &list)?;
                    }
                }
                tx.execute(
                    "UPDATE rooms SET state='open',name=?,ends=?,nonce=NULL WHERE id=?",
                    params![name, ends, room],
                )?;
                tx.execute("DELETE FROM members WHERE room=?", [room])?;
                tx.execute("DELETE FROM presence WHERE room=?", [room])?;
                if let Some(presence) = presence {
                    for (id, p) in presence {
                        tx.execute(
                            "INSERT INTO presence VALUES(?,?,?)",
                            params![room, id, serde_json::to_string(&p)?],
                        )?;
                    }
                }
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
                if let Some(roster) = roster {
                    Self::install_roster(&tx, &self.me, room, host, &roster)?;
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
        if newest.is_some() {
            self.newest = newest;
        }
        Ok(())
    }
    // Never trust a recipient named by the sender. Recover it from the
    // signed human question and require its intended responder's signature.
    fn recipient(tx: &Connection, response: &Message) -> Fallible<String> {
        let prev: String = tx.query_row(
            "SELECT packet FROM events WHERE room=? AND id=?",
            params![response.room, response.reply_to],
            |r| r.get(0),
        )?;
        let parent: Signed = serde_json::from_str(&prev)?;
        if !parent.verify(&response.room)
            || parent.message.kind != "human"
            || parent.message.reply_to.is_some()
            || parent.message.target.as_deref() != Some(&response.author)
        {
            return Err("not addressed".into());
        }
        Ok(parent.message.author)
    }
    fn insert(tx: &Connection, signed: &Signed, delivered: bool) -> Fallible<()> {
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
    fn validate_post(tx: &Connection, signed: &Signed, room: &str, peer: &str) -> Fallible<()> {
        let m = &signed.message;
        if m.author != peer || !signed.verify(room) || m.at > now() + SKEW {
            return Err("invalid signed post".into());
        }
        if let Some(t) = &m.target {
            tx.query_row(
                "SELECT 1 FROM members WHERE room=? AND device=? AND state='open' AND guest=0",
                params![room, t],
                |_| Ok(()),
            )?;
        }
        let list = Self::channel_list(tx, room)?;
        match list.channels.iter().find(|c| c.id == m.channel_id()) {
            None => return refuse("unknown_channel"),
            Some(c) if c.archived => return refuse("channel_archived"),
            Some(_) => {}
        }
        if m.kind == "human"
            && let Some(parent) = &m.reply_to
        {
            Self::reply_parent(tx, room, parent, peer)?;
        }
        if let Some(parent) = &m.reply_to
            && Self::parent_channel(tx, room, parent)?.as_deref() != Some(m.channel_id())
        {
            return refuse("invalid_channel");
        }
        if m.kind != "human" && m.reply_to.is_some() {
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
    // A human reply must name a public message that the author could read in
    // this room. Private receipts and refused or pre-admission history do not
    // qualify, and the reply never reveals anything about its parent itself.
    fn reply_parent(tx: &Connection, room: &str, parent: &str, author: &str) -> Fallible<()> {
        tx.query_row(
            "SELECT 1 FROM events e WHERE e.room=? AND e.id=? AND e.delivered>=0
             AND json_extract(e.packet,'$.message.kind') IN ('human','pigeon')
             AND NOT EXISTS(SELECT 1 FROM private_receipts WHERE seq=e.seq)
             AND e.seq>COALESCE((SELECT first_seq FROM members WHERE room=? AND device=?),0)",
            params![room, parent, room, author],
            |_| Ok(()),
        )?;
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
        let member = self
            .db
            .query_row(
                "SELECT 1 FROM members m JOIN rooms r ON r.id=m.room WHERE m.room=? AND m.device=?
                 AND m.state IN ('open','pending') AND r.host=? AND r.state='open'",
                params![room, peer, self.me],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        // Builds before protocol 2 never announced one.
        if r.protocol.unwrap_or(1) < MIN_PROTOCOL {
            self.mark_outdated(peer, room)?;
            return Ok(Response::UpdateRequired {
                protocol: PROTOCOL,
                app: APP_VERSION.into(),
            });
        }
        if member {
            self.db.execute(
                "DELETE FROM compat WHERE room=? AND device=?",
                params![room, peer],
            )?;
            if let Some(seen) = Self::saw(&self.db, &self.newest, r.app.as_deref(), r.protocol)? {
                self.newest = Some(seen);
            }
        }
        let own_presence = self.own_presence()?;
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
            tx.execute(
                "DELETE FROM presence WHERE room=? AND device=?",
                params![room, peer],
            )?;
            tx.commit()?;
            return Ok(Response::Removed);
        }
        // A device that was declined or removed may ask again, but only with
        // a fresh, unused link. It waits for approval like anyone else.
        // Clients may keep resending a spent link, so only an unused one counts.
        let refused = existing
            .as_ref()
            .is_some_and(|(state, ..)| state == "declined" || state == "removed");
        let fresh = refused && match r.nonce.as_ref().filter(|s| valid_id(s, 64)) {
            Some(token) => tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM invite_tokens WHERE room=? AND proof=? AND expires>?)",
                params![room, &Sha256::digest(token.as_bytes())[..], now()],
                |row| row.get::<_, bool>(0),
            )?,
            None => false,
        };
        let existing = existing.filter(|_| !fresh);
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
                    // An expired invite is declined exactly like a wrong secret.
                    "DELETE FROM invite_tokens WHERE room=? AND proof=? AND expires>?",
                    params![room, &Sha256::digest(token.as_bytes())[..], now()],
                )? != 1
            {
                return Ok(Response::Declined);
            }
            tx.execute(
                "INSERT OR REPLACE INTO members VALUES(?,?,?,?,?,'pending',0)",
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
        if !guest && r.protocol.is_some_and(|p| p >= PRESENCE_PROTOCOL) {
            if let Some(p) = r.presence.as_ref().filter(|p| p.valid()) {
                tx.execute(
                    "INSERT OR REPLACE INTO presence VALUES(?,?,?)",
                    params![room, peer, serde_json::to_string(p)?],
                )?;
            } else {
                tx.execute(
                    "DELETE FROM presence WHERE room=? AND device=?",
                    params![room, peer],
                )?;
            }
        } else {
            tx.execute(
                "DELETE FROM presence WHERE room=? AND device=?",
                params![room, peer],
            )?;
        }
        if let Some(relay) = r.relay.filter(|n| usize::from(*n) < RELAYS.len()) {
            tx.execute(
                "INSERT OR REPLACE INTO seats VALUES(?,?,?)",
                params![room, peer, relay],
            )?;
        }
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
            // Human replies are ordinary chat: many may share one parent.
            if event.message.kind != "human"
                && tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM events WHERE room=? AND reply_to=? AND id!=?
                     AND json_extract(packet,'$.message.kind') IN ('pigeon','ask_status'))",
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
        // Team boards travel only between native peers on BOARD_PROTOCOL or
        // later. Browser guests and older builds never see them.
        let board_peer = !guest && r.protocol.is_some_and(|p| p >= BOARD_PROTOCOL);
        if let Some(post) = r.board.as_ref().filter(|_| board_peer) {
            Self::host_board(&tx, peer, post)?;
        }
        let boards = match r.boards.filter(|_| board_peer) {
            Some(after) => {
                let mut stmt = tx.prepare(
                    "SELECT seq,packet FROM boards WHERE room=?1 AND seq>?2
                     AND author IN (SELECT device FROM members WHERE room=?1 AND state='open' AND guest=0)
                     ORDER BY seq LIMIT ?3",
                )?;
                let rows = stmt.query_map(
                    params![room, after.min(i64::MAX as u64), MAX_MEMBERS],
                    |row| Ok((row.get::<_, u64>(0)?, row.get::<_, String>(1)?)),
                )?;
                let mut boards = Vec::new();
                for row in rows {
                    let (n, raw) = row?;
                    boards.push((n, serde_json::from_str(&raw)?));
                }
                boards
            }
            None => Vec::new(),
        };
        let channels = match r.channels {
            Some(held) => {
                let list = Self::host_channels(&tx, &self.key, room)?;
                (list.channels.version != held).then_some(list)
            }
            None => None,
        };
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
        // Browser guests cannot accept direct connections; only native
        // members need the lease that lets them reach each other.
        let roster = if guest {
            None
        } else {
            Self::host_roster(&tx, &self.key, &self.me, room)?
        };
        let presence = if !guest && r.protocol.is_some_and(|p| p >= PRESENCE_PROTOCOL) {
            let mut list = vec![(self.me.clone(), own_presence)];
            let mut st = tx.prepare("SELECT device,packet FROM presence WHERE room=? AND device IN (SELECT device FROM members WHERE room=? AND state='open' AND guest=0)")?;
            for row in st.query_map(params![room, room], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })? {
                let (id, raw) = row?;
                if id != self.me
                    && let Ok(p) = serde_json::from_str::<Presence>(&raw)
                    && p.valid()
                {
                    list.push((id, p));
                }
            }
            Some(list)
        } else {
            None
        };
        tx.commit()?;
        let mut response = Response::Open {
            name,
            presence,
            members,
            events,
            accepted,
            protocol: Some(PROTOCOL),
            app: Some(APP_VERSION.into()),
            roster,
            ends,
            channels,
            boards,
        };
        // A full channel list (topics, context and pins) and a page of
        // large messages may not fit together. Send fewer events, then fewer
        // boards; the member's cursors pick up the rest on its next poll.
        while serde_json::to_vec(&response)?.len() > MAX_RESPONSE {
            let Response::Open { events, boards, .. } = &mut response else {
                break;
            };
            if events.pop().is_none() && boards.pop().is_none() {
                break;
            }
        }
        Ok(response)
    }
    /// The host signs the current native membership with a fresh lease. The
    /// revision rises whenever the member set or a name changes, so a member
    /// can tell a newer roster from a replayed older one. The lease never
    /// runs past the room's end time.
    pub(crate) fn host_roster(
        tx: &Connection,
        key: &SigningKey,
        me: &str,
        room: &str,
    ) -> Fallible<Option<SignedRoster>> {
        let (relay, ends): (u8, Option<u64>) = tx.query_row(
            "SELECT relay,ends FROM rooms WHERE id=? AND host=?",
            params![room, me],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let members = {
            let mut st = tx.prepare(
                "SELECT m.device,m.name,COALESCE(s.relay,?) FROM members m
                 LEFT JOIN seats s ON s.room=m.room AND s.device=m.device
                 WHERE m.room=? AND m.state='open' AND m.guest=0 ORDER BY m.rowid",
            )?;
            st.query_map(params![relay, room], |r| {
                Ok(Seat {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    relay: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let now = now();
        let expires = ends.map_or(now + LEASE, |e| e.min(now + LEASE));
        if expires <= now {
            return Ok(None);
        }
        let mut revision = 1;
        if let Some(prior) = Self::roster_of(tx, room)? {
            let p = &prior.roster;
            if p.members == members {
                if p.issued <= now
                    && now - p.issued < REISSUE
                    && now < p.expires
                    && p.expires <= expires
                {
                    return Ok(Some(prior));
                }
                // A lease cut short by the room's end must replace the longer
                // one members hold, even if signed in the same second.
                revision = p.revision + u64::from(expires < p.expires);
            } else {
                revision = p.revision + 1;
            }
        }
        let signed = Roster {
            room: room.into(),
            host: me.into(),
            revision,
            issued: now,
            expires,
            members,
        }
        .sign(key)
        .ok_or("cannot sign roster")?;
        tx.execute(
            "INSERT OR REPLACE INTO rosters VALUES(?,?)",
            params![room, serde_json::to_string(&signed)?],
        )?;
        Ok(Some(signed))
    }
    pub(crate) fn roster_of(db: &Connection, room: &str) -> Fallible<Option<SignedRoster>> {
        let raw: Option<String> = db
            .query_row("SELECT packet FROM rosters WHERE room=?", [room], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(raw.map(|raw| serde_json::from_str(&raw)).transpose()?)
    }
    /// Keep only the newest roster the pinned host signed. A roster at the
    /// same revision with a different member set is a conflict and fails
    /// closed. A newer roster without this device means it was removed.
    pub(crate) fn install_roster(
        tx: &Connection,
        me: &str,
        room: &str,
        host: &str,
        signed: &SignedRoster,
    ) -> Fallible<bool> {
        let r = &signed.roster;
        if !signed.verify(room, host) || r.issued > now() + SKEW {
            return Err("invalid roster".into());
        }
        if let Some(prior) = Self::roster_of(tx, room)? {
            let p = &prior.roster;
            if r.revision < p.revision {
                return Ok(false);
            }
            if r.revision == p.revision {
                if r.members != p.members {
                    return Err("conflicting roster".into());
                }
                if r.issued <= p.issued {
                    return Ok(false);
                }
                tx.execute(
                    "UPDATE rosters SET packet=? WHERE room=?",
                    params![serde_json::to_string(signed)?, room],
                )?;
                return Ok(true);
            }
        }
        if r.seat(me).is_none() {
            tx.execute(
                "UPDATE rooms SET state='removed',nonce=NULL WHERE id=? AND state='open'",
                [room],
            )?;
            tx.execute("DELETE FROM members WHERE room=?", [room])?;
            tx.execute("DELETE FROM presence WHERE room=?", [room])?;
            tx.execute("DELETE FROM rosters WHERE room=?", [room])?;
            return Ok(true);
        }
        tx.execute(
            "INSERT OR REPLACE INTO rosters VALUES(?,?)",
            params![room, serde_json::to_string(signed)?],
        )?;
        let mut st = tx.prepare("SELECT device FROM members WHERE room=? AND guest=0")?;
        let known = st
            .query_map([room], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for device in known.iter().filter(|d| r.seat(d).is_none()) {
            tx.execute(
                "DELETE FROM members WHERE room=? AND device=?",
                params![room, device],
            )?;
            tx.execute(
                "DELETE FROM presence WHERE room=? AND device=?",
                params![room, device],
            )?;
        }
        for seat in r.members.iter().filter(|s| !known.contains(&s.id)) {
            tx.execute(
                "INSERT OR IGNORE INTO members VALUES(?,?,?,0,0,'open',0)",
                params![room, seat.id, seat.name],
            )?;
        }
        Ok(true)
    }
    /// The live roster for a member room whose host is away, if this device
    /// is still in it.
    fn direct_roster(&self, room: &str) -> Fallible<Option<SignedRoster>> {
        let away: Option<String> = self
            .db
            .query_row(
                "SELECT host FROM rooms WHERE id=? AND host!=? AND state='open' AND seen<?
                 AND (ends IS NULL OR ends>?)",
                params![room, self.me, now().saturating_sub(AWAY), now()],
                |r| r.get(0),
            )
            .optional()?;
        if away.is_none() {
            return Ok(None);
        }
        Ok(Self::roster_of(&self.db, room)?
            .filter(|r| r.roster.live(now()) && r.roster.seat(&self.me).is_some()))
    }
    /// Members to push to directly: other native members of rooms whose host
    /// has not answered recently, while this device holds a live lease. Each
    /// comes with the relays to try, in order: the host's own relays when the
    /// invite named them (members follow the host there, so both ends are on
    /// them), otherwise the built-ins from the member's home relay. Never a
    /// relay the host did not list.
    pub fn peer_plan(&self) -> Fallible<Vec<(String, String, Vec<String>)>> {
        let mut st = self.db.prepare(
            "SELECT r.id,r.relay,r.relays FROM rooms r JOIN rosters p ON p.room=r.id
             WHERE r.host!=? AND r.state='open' ORDER BY r.rowid",
        )?;
        let rooms = st
            .query_map([&self.me], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, u8>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut plan = Vec::new();
        for (room, relay, relays) in rooms {
            let Some(custom) = Self::room_relays(relays) else {
                continue;
            };
            if let Some(signed) = self.direct_roster(&room)? {
                let r = &signed.roster;
                for seat in &r.members {
                    if seat.id != self.me && seat.id != r.host {
                        let start = if custom.is_some() { relay } else { seat.relay };
                        plan.push((
                            room.clone(),
                            seat.id.clone(),
                            relay_order(custom.as_deref(), start),
                        ));
                    }
                }
            }
        }
        Ok(plan)
    }
    /// The next own message this peer has not acknowledged. A private ask
    /// status is only ever offered to the person who asked.
    pub fn peer_request(&self, room: &str, peer: &str) -> Fallible<PeerRequest> {
        let roster = self.direct_roster(room)?.ok_or("no live roster")?;
        let mut st = self.db.prepare(
            "SELECT packet FROM events e WHERE room=? AND author=? AND delivered=0
             AND NOT EXISTS(SELECT 1 FROM peer_acks a WHERE a.room=e.room AND a.id=e.id AND a.peer=?)
             ORDER BY seq LIMIT 32",
        )?;
        let rows = st
            .query_map(params![room, self.me, peer], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut post = None;
        for raw in rows {
            let signed: Signed = serde_json::from_str(&raw)?;
            if signed.message.kind == "ask_status"
                && Self::recipient(&self.db, &signed.message)? != peer
            {
                continue;
            }
            post = Some(signed);
            break;
        }
        Ok(PeerRequest {
            room: room.into(),
            roster,
            post,
        })
    }
    pub fn peer_apply(
        &mut self,
        peer: &str,
        req: &PeerRequest,
        reply: PeerResponse,
    ) -> Fallible<()> {
        let room = &req.room;
        let host: String = self.db.query_row(
            "SELECT host FROM rooms WHERE id=? AND state='open'",
            [room],
            |r| r.get(0),
        )?;
        let posted = req.post.as_ref().map(|p| p.message.id.as_str());
        let tx = self.db.transaction()?;
        match reply {
            PeerResponse::Open { roster, accepted } => {
                Self::install_roster(&tx, &self.me, room, &host, &roster)?;
                if let Some(id) = accepted {
                    if posted != Some(id.as_str()) {
                        return Err("unexpected peer receipt".into());
                    }
                    tx.execute(
                        "INSERT OR IGNORE INTO peer_acks VALUES(?,?,?,1)",
                        params![room, id, peer],
                    )?;
                }
                tx.execute(
                    "UPDATE members SET seen=? WHERE room=? AND device=?",
                    params![now(), room, peer],
                )?;
            }
            PeerResponse::Rejected { id } => {
                if posted != Some(id.as_str()) {
                    return Err("unexpected peer refusal".into());
                }
                // The host may still accept it; this peer will not be asked again.
                tx.execute(
                    "INSERT OR IGNORE INTO peer_acks VALUES(?,?,?,0)",
                    params![room, id, peer],
                )?;
            }
            PeerResponse::Closed { roster } => {
                if let Some(roster) = roster {
                    Self::install_roster(&tx, &self.me, room, &host, &roster)?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }
    /// Accept a member's own message while the host is away. The connected
    /// endpoint must be the author, and both sides must be in this device's
    /// newest live roster. Acknowledge only committed rows.
    pub fn peer_accept(&mut self, peer: &str, req: PeerRequest) -> Fallible<PeerResponse> {
        let room = &req.room;
        let closed = PeerResponse::Closed { roster: None };
        if !valid_id(room, 32) || peer == self.me || key(peer).is_none() {
            return Ok(closed);
        }
        let host: Option<String> = self
            .db
            .query_row(
                "SELECT host FROM rooms WHERE id=? AND host!=? AND state='open'
                 AND (ends IS NULL OR ends>?)",
                params![room, self.me, now()],
                |r| r.get(0),
            )
            .optional()?;
        // An ended room takes no direct delivery, even inside its purge grace.
        let Some(host) = host else {
            return Ok(closed);
        };
        let mut tx = self.db.transaction()?;
        // Anyone can relay a roster, but only the pinned host can sign one.
        if req.roster.verify(room, &host) {
            Self::install_roster(&tx, &self.me, room, &host, &req.roster)?;
        }
        let mine = Self::roster_of(&tx, room)?;
        let Some(mine) = mine else {
            tx.commit()?;
            return Ok(closed);
        };
        let r = &mine.roster;
        if r.seat(&self.me).is_none() || r.seat(peer).is_none() || peer == host {
            // Do not disclose current membership to someone outside it.
            tx.commit()?;
            return Ok(closed);
        }
        if !r.live(now()) {
            tx.commit()?;
            return Ok(PeerResponse::Closed { roster: Some(mine) });
        }
        let mut accepted = None;
        if let Some(post) = req.post {
            let id = post.message.id.clone();
            let sp = tx.savepoint()?;
            let ok = (|| -> Fallible<()> {
                let m = &post.message;
                Self::validate_post(&sp, &post, room, peer)?;
                if m.kind == "ask_status" && Self::recipient(&sp, m)? != self.me {
                    return Err("receipt addressed to someone else".into());
                }
                if m.reply_to.is_some()
                    && sp.query_row(
                        "SELECT EXISTS(SELECT 1 FROM events WHERE room=? AND reply_to=? AND id!=?)",
                        params![room, m.reply_to, m.id],
                        |row| row.get::<_, bool>(0),
                    )?
                {
                    return Err("reply already answered".into());
                }
                Self::insert(&sp, &post, true)
            })();
            if ok.is_err() {
                drop(sp);
                tx.commit()?;
                return Ok(PeerResponse::Rejected { id });
            }
            sp.commit()?;
            accepted = Some(id);
        }
        tx.execute(
            "UPDATE members SET seen=? WHERE room=? AND device=?",
            params![now(), room, peer],
        )?;
        tx.commit()?;
        Ok(PeerResponse::Open {
            roster: mine,
            accepted,
        })
    }
    fn stored_channels(db: &Connection, room: &str) -> Fallible<Option<SignedChannels>> {
        let raw: Option<String> = db
            .query_row(
                "SELECT packet FROM channel_lists WHERE room=?",
                [room],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw.map(|raw| serde_json::from_str(&raw)).transpose()?)
    }
    fn store_channels(db: &Connection, list: &SignedChannels) -> Fallible<()> {
        db.execute(
            "INSERT OR REPLACE INTO channel_lists(room,version,packet) VALUES(?,?,?)",
            params![
                list.channels.room,
                list.channels.version,
                serde_json::to_string(list)?
            ],
        )?;
        Ok(())
    }
    /// The newest list this device holds, or the `#general`-only list every
    /// room starts with (rooms created before channels, or not yet synced).
    fn channel_list(db: &Connection, room: &str) -> Fallible<Channels> {
        Ok(
            Self::stored_channels(db, room)?
                .map_or_else(|| Channels::initial(room), |c| c.channels),
        )
    }
    /// Host only: sign the next version of the list and keep it.
    fn publish(db: &Connection, key: &SigningKey, mut list: Channels) -> Fallible<SignedChannels> {
        list.version += 1;
        let signed = list.sign(key).ok_or("invalid channel list")?;
        Self::store_channels(db, &signed)?;
        Ok(signed)
    }
    fn host_channels(db: &Connection, key: &SigningKey, room: &str) -> Fallible<SignedChannels> {
        match Self::stored_channels(db, room)? {
            Some(list) => Ok(list),
            None => Self::publish(db, key, Channels::initial(room)),
        }
    }
    fn parent_channel(db: &Connection, room: &str, id: &str) -> Fallible<Option<String>> {
        let raw: Option<String> = db
            .query_row(
                "SELECT packet FROM events WHERE room=? AND id=?",
                params![room, id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw
            .map(|raw| serde_json::from_str::<Signed>(&raw))
            .transpose()?
            .map(|p| p.message.channel_id().to_owned()))
    }
    fn channel_rows(list: &Channels) -> Vec<Value> {
        list.channels
            .iter()
            .enumerate()
            .map(|(i, c)| {
                json!({"id":c.id,"name":c.name,"category":c.category,"archived":c.archived,
                    "general":c.id==list.room,"position":i+1,"topic":c.topic,
                    "context":c.context,"pins":c.pins})
            })
            .collect()
    }
    fn channel_key(req: &Value) -> Fallible<Option<&str>> {
        match req.get("channel") {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) if !s.is_empty() && s.len() <= 128 => Ok(Some(s)),
            _ => refuse("invalid_channel"),
        }
    }
    /// Host-only channel edit. The closure changes the list and returns the
    /// ID of the channel it touched; the result is signed as a new version.
    fn require_owner(db: &Connection, room: &str, me: &str) -> Fallible<()> {
        let host: Option<String> = db
            .query_row(
                "SELECT host FROM rooms WHERE id=? AND state='open'",
                [room],
                |r| r.get(0),
            )
            .optional()?;
        match host {
            None => refuse("room_unavailable"),
            Some(h) if h != me => refuse("not_owner"),
            Some(_) => Ok(()),
        }
    }
    fn edit_channels(
        &mut self,
        room: &str,
        edit: impl FnOnce(&mut Channels) -> Fallible<String>,
    ) -> Fallible<Value> {
        let tx = self.db.transaction()?;
        Self::require_owner(&tx, room, &self.me)?;
        let mut list = Self::channel_list(&tx, room)?;
        let id = edit(&mut list)?;
        let signed = Self::publish(&tx, &self.key, list)?;
        tx.commit()?;
        let rows = Self::channel_rows(&signed.channels);
        let mut row = rows
            .into_iter()
            .find(|c| c["id"] == id.as_str())
            .ok_or("missing channel")?;
        row["room"] = json!(room);
        row["version"] = json!(signed.channels.version);
        Ok(row)
    }
    fn channel_op(&mut self, op: &str, room: &str, req: &Value) -> Fallible<Value> {
        let text = |k: &str| match req.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            _ => Err(Box::new(Refused("invalid")) as Box<dyn std::error::Error + Send + Sync>),
        };
        let category = match text("category")? {
            Some(c) if c.is_empty() => Some(None),
            Some(c) if valid_name(&c) => Some(Some(c)),
            Some(_) => return refuse("invalid_category"),
            None => None,
        };
        let name = text("name")?;
        let key = Self::channel_key(req)?.map(str::to_owned);
        let find = |list: &Channels| -> Fallible<usize> {
            let id = list
                .find(key.as_deref().ok_or(Refused("invalid_channel"))?)
                .ok_or(Refused("unknown_channel"))?
                .id
                .clone();
            Ok(list.channels.iter().position(|c| c.id == id).unwrap_or(0))
        };
        let check_name = |list: &Channels, name: Option<String>, skip: Option<usize>| {
            let name = name
                .filter(|n| valid_channel_name(n))
                .ok_or(Refused("invalid_name"))?;
            if list
                .channels
                .iter()
                .enumerate()
                .any(|(i, c)| Some(i) != skip && same_name(&c.name, &name))
            {
                return refuse("channel_exists");
            }
            Ok(name)
        };
        match op {
            "channel_create" => {
                let id = hex(&random::<16>()?);
                self.edit_channels(room, |list| {
                    let name = check_name(list, name, None)?;
                    if list.channels.len() >= MAX_CHANNELS {
                        return refuse("channel_limit");
                    }
                    list.channels.push(Channel {
                        id: id.clone(),
                        name,
                        category: category.flatten(),
                        archived: false,
                        topic: None,
                        context: Context::default(),
                        pins: Vec::new(),
                    });
                    Ok(id)
                })
            }
            "channel_rename" => self.edit_channels(room, |list| {
                let i = find(list)?;
                list.channels[i].name = check_name(list, name, Some(i))?;
                Ok(list.channels[i].id.clone())
            }),
            "channel_archive" => {
                let archived = match req.get("archived") {
                    None => true,
                    Some(Value::Bool(b)) => *b,
                    Some(_) => return refuse("invalid"),
                };
                self.edit_channels(room, |list| {
                    let i = find(list)?;
                    if list.channels[i].id == room {
                        return refuse("general_channel");
                    }
                    list.channels[i].archived = archived;
                    Ok(list.channels[i].id.clone())
                })
            }
            "channel_move" => {
                let position = match req.get("position") {
                    None => None,
                    Some(p) => Some(
                        p.as_u64()
                            .filter(|p| (1..=MAX_CHANNELS as u64).contains(p))
                            .ok_or(Refused("invalid_position"))? as usize,
                    ),
                };
                if position.is_none() && category.is_none() {
                    return refuse("invalid");
                }
                self.edit_channels(room, |list| {
                    let i = find(list)?;
                    if let Some(category) = category {
                        list.channels[i].category = category;
                    }
                    let channel = list.channels.remove(i);
                    let id = channel.id.clone();
                    let to = position.map_or(i, |p| p - 1);
                    if to > list.channels.len() {
                        return refuse("invalid_position");
                    }
                    list.channels.insert(to, channel);
                    Ok(id)
                })
            }
            "channel_topic" => {
                let mut changes = Vec::new();
                for field in std::iter::once("topic").chain(Context::FIELDS) {
                    let (max, code) = if field == "topic" {
                        (MAX_TOPIC, "invalid_topic")
                    } else {
                        (MAX_CONTEXT, "invalid_context")
                    };
                    match text(field)? {
                        None => {}
                        Some(v) if v.is_empty() => changes.push((field, None)),
                        Some(v) if valid_note(&v, max) => changes.push((field, Some(v))),
                        Some(_) => return refuse(code),
                    }
                }
                if changes.is_empty() {
                    return refuse("invalid");
                }
                let key = key.unwrap_or_else(|| room.to_owned());
                self.edit_channels(room, |list| {
                    let c = Self::open_channel(list, &key)?;
                    for (field, value) in changes {
                        match c.context.field_mut(field) {
                            Some(slot) => *slot = value,
                            None => c.topic = value,
                        }
                    }
                    Ok(c.id.clone())
                })
            }
            "pin" | "unpin" => {
                let message = text("message")?
                    .filter(|m| valid_id(m, 32))
                    .ok_or(Refused("unknown_message"))?;
                Self::require_owner(&self.db, room, &self.me)?;
                let key = key.unwrap_or_else(|| room.to_owned());
                let channel = Self::channel_list(&self.db, room)?
                    .find(&key)
                    .ok_or(Refused("unknown_channel"))?
                    .id
                    .clone();
                // Only a public message the host accepted into this channel.
                if op == "pin"
                    && Self::pinnable(&self.db, room, &message)?.as_deref() != Some(&channel)
                {
                    return refuse("unknown_message");
                }
                self.edit_channels(room, |list| {
                    let c = Self::open_channel(list, &channel)?;
                    if op == "unpin" {
                        c.pins.retain(|p| p != &message);
                    } else if !c.pins.contains(&message) {
                        if c.pins.len() >= MAX_PINS {
                            return refuse("pin_limit");
                        }
                        c.pins.push(message);
                    }
                    Ok(c.id.clone())
                })
            }
            _ => refuse("invalid"),
        }
    }
    fn open_channel<'a>(list: &'a mut Channels, key: &str) -> Fallible<&'a mut Channel> {
        let id = list.find(key).ok_or(Refused("unknown_channel"))?.id.clone();
        let c = list
            .channels
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or(Refused("unknown_channel"))?;
        if c.archived {
            return refuse("channel_archived");
        }
        Ok(c)
    }
    /// The channel of a delivered, public message, or None.
    fn pinnable(db: &Connection, room: &str, id: &str) -> Fallible<Option<String>> {
        let raw: Option<String> = db
            .query_row(
                "SELECT packet FROM events WHERE room=? AND id=? AND delivered=1
                 AND NOT EXISTS(SELECT 1 FROM private_receipts WHERE seq=events.seq)",
                params![room, id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw
            .map(|raw| serde_json::from_str::<Signed>(&raw))
            .transpose()?
            .filter(|s| s.message.kind != "ask_status")
            .map(|s| s.message.channel_id().to_owned()))
    }
    fn pins(&self, room: &str, req: &Value) -> Fallible<Value> {
        let list = Self::channel_list(&self.db, room)?;
        let key = Self::channel_key(req)?.unwrap_or(room);
        let channel = list.find(key).ok_or(Refused("unknown_channel"))?;
        let mut rows = Vec::new();
        for id in &channel.pins {
            // A member admitted after a message was posted never receives
            // it, so a pin may name a message this device does not hold.
            let found: Option<(String, i64)> = self
                .db
                .query_row(
                    "SELECT packet,delivered FROM events WHERE room=? AND id=?
                     AND NOT EXISTS(SELECT 1 FROM private_receipts WHERE seq=events.seq AND recipient!=?)",
                    params![room, id, self.me],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let message = match found {
                Some((raw, delivered)) => {
                    wire_value(&serde_json::from_str(&raw)?, &self.me, delivered == 1)?
                }
                None => Value::Null,
            };
            rows.push(json!({"id":id,"message":message}));
        }
        Ok(json!({"room":room,"channel":channel.id,"pins":rows}))
    }
    fn summary(&self, room: &str) -> Fallible<Value> {
        let (name, host, mut state, seen, ends): (String, String, String, u64, Option<u64>) =
            self.db.query_row(
                "SELECT name,host,state,seen,ends FROM rooms WHERE id=?",
                [room],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )?;
        let owner = host == self.me;
        if !owner
            && matches!(state.as_str(), "open" | "pending")
            && now().saturating_sub(seen) > AWAY
        {
            state = "offline".to_string();
        }
        let mut problems = std::collections::BTreeMap::new();
        let mut st = self
            .db
            .prepare("SELECT device,problem FROM compat WHERE room=?")?;
        for row in st.query_map([room], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })? {
            let (device, problem) = row?;
            problems.insert(device, problem);
        }
        let row = |m: &Member| -> Fallible<Value> {
            let mut row = serde_json::to_value(m)?;
            if owner && problems.get(&m.id).is_some_and(|p| p == "outdated") {
                row["outdated"] = json!(true);
            }
            Ok(row)
        };
        // Host away, but a live signed roster still lets members reach each other.
        let direct = state == "offline" && self.direct_roster(room)?.is_some();
        let mut members = Vec::new();
        for m in Self::roster(&self.db, room, &self.me, "open")? {
            let mut row = row(&m)?;
            row["mine"] = json!(m.id == self.me);
            if !m.guest && m.online {
                let p = if m.id == self.me {
                    Some(self.own_presence()?)
                } else {
                    let raw: Option<String> = self
                        .db
                        .query_row(
                            "SELECT packet FROM presence WHERE room=? AND device=?",
                            params![room, m.id],
                            |r| r.get(0),
                        )
                        .optional()?;
                    raw.and_then(|s| serde_json::from_str::<Presence>(&s).ok())
                        .filter(Presence::valid)
                };
                if let Some(p) = p {
                    row["presence"] = serde_json::to_value(p)?;
                }
            }
            members.push(row);
        }
        let mut pending = Vec::new();
        if owner {
            for m in Self::roster(&self.db, room, &self.me, "pending")? {
                pending.push(row(&m)?);
            }
        }
        let (unread, mentions, first_unread) = self.unread(room)?;
        let mut summary = json!({"id":room,"name":name,"owner":owner,"state":state,"ends":ends,"direct":direct,"mine":self.me,"members":members,"pending":pending,
            "unread":unread,"mentions":mentions,"first_unread":first_unread});
        if let Some(problem) = problems.get(&host).filter(|_| !owner) {
            summary["compat"] = json!(problem);
        }
        Ok(summary)
    }
    /// Messages from others after this device's private read cursor. Own
    /// messages, request receipts and other members' private receipts never count.
    fn unread(&self, room: &str) -> Fallible<(u64, u64, Option<String>)> {
        let (unread, mentions, first): (u64, u64, Option<i64>) = self.db.query_row(
            "SELECT COUNT(*),
                COALESCE(SUM(json_extract(e.packet,'$.message.target') IS ?2),0),
                MIN(e.seq)
             FROM events e
             WHERE e.room=?1 AND e.author!=?2 AND e.delivered=1
               AND e.seq>COALESCE((SELECT seq FROM reads WHERE room=?1),0)
               AND json_extract(e.packet,'$.message.kind') IN ('human','pigeon')
               AND NOT EXISTS(SELECT 1 FROM private_receipts p WHERE p.seq=e.seq AND p.recipient!=?2)",
            params![room, self.me],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let first_unread = match first {
            Some(seq) => Some(self.db.query_row(
                "SELECT id FROM events WHERE seq=?",
                [seq],
                |r| r.get(0),
            )?),
            None => None,
        };
        Ok((unread, mentions, first_unread))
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
            "presence_set" => {
                let p: Presence = serde_json::from_value(req["presence"].clone())?;
                if !p.valid() {
                    return Err("invalid presence".into());
                }
                self.db.execute("INSERT INTO settings VALUES('presence',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value WHERE value!=excluded.value", [serde_json::to_string(&p)?])?;
                Ok(json!({"ok":true}))
            }
            "rooms" => {
                let mut st = self.db.prepare("SELECT id FROM rooms ORDER BY rowid")?;
                let mut rows = Vec::new();
                for id in st.query_map([], |r| r.get::<_, String>(0))? {
                    rows.push(self.summary(&id?)?);
                }
                Ok(json!(rows))
            }
            "members" => self.summary(room),
            "read" => {
                let latest: i64 = self.db.query_row(
                    "SELECT (SELECT COALESCE(MAX(seq),0) FROM events WHERE room=r.id) FROM rooms r WHERE r.id=?",
                    [room],
                    |r| r.get(0),
                )?;
                let through = match req.get("through") {
                    None => latest,
                    Some(id) => self.db.query_row(
                        "SELECT seq FROM events WHERE room=? AND id=?
                         AND NOT EXISTS(SELECT 1 FROM private_receipts WHERE seq=events.seq AND recipient!=?)",
                        params![room, id.as_str().ok_or("through")?, self.me],
                        |r| r.get(0),
                    )?,
                };
                self.db.execute(
                    "INSERT INTO reads(room,seq) VALUES(?1,?2)
                     ON CONFLICT(room) DO UPDATE SET seq=MAX(seq,excluded.seq)",
                    params![room, through],
                )?;
                let (unread, mentions, first_unread) = self.unread(room)?;
                Ok(
                    json!({"room":room,"unread":unread,"mentions":mentions,"first_unread":first_unread}),
                )
            }
            "relays" => self.network_settings(),
            "relays_set" => self.set_relays(req),
            "invite" => {
                let ttl = match req.get("expires") {
                    None | Some(Value::Null) => INVITE_DEFAULT_SECS,
                    Some(v) => v
                        .as_u64()
                        .filter(|t| (INVITE_MIN_SECS..=INVITE_MAX_SECS).contains(t))
                        .ok_or(INVALID_EXPIRY)?,
                };
                let expires = now() + ttl;
                let tx = self.db.transaction()?;
                let id = if room == "local" {
                    let id = hex(&random::<16>()?);
                    let mine = format!("{}'s room", self.name);
                    let name = req["name"].as_str().unwrap_or(if valid_name(&mine) {
                        &mine
                    } else {
                        "Team"
                    });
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
                    Self::host_channels(&tx, &self.key, &id)?;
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
                let own = Self::stored_relays(&tx)?;
                let relays = (!own.is_empty()).then_some(own);
                // The index names the current home relay in whichever list
                // the invite carries; it may lag a settings change by a tick.
                let len = relays.as_ref().map_or(RELAYS.len(), Vec::len);
                let relay = if usize::from(relay) < len { relay } else { 0 };
                tx.execute(
                    "INSERT INTO invite_tokens(room,proof,expires) VALUES(?,?,?)",
                    params![id, &Sha256::digest(nonce.as_bytes())[..], expires],
                )?;
                // Every unused link stays valid until it is used or expires.
                // Keep the newest few so an old pile of links can't grow forever.
                tx.execute(
                    "DELETE FROM invite_tokens WHERE room=?1 AND (expires<=?3 OR rowid NOT IN
                     (SELECT rowid FROM invite_tokens WHERE room=?1 ORDER BY rowid DESC LIMIT ?2))",
                    params![id, MAX_OPEN_INVITES, now()],
                )?;
                // Every unused link stays valid until it is used. Keep the
                // newest few so an old pile of links can't grow forever.
                tx.execute(
                    "DELETE FROM invite_tokens WHERE room=?1 AND rowid NOT IN
                     (SELECT rowid FROM invite_tokens WHERE room=?1 ORDER BY rowid DESC LIMIT ?2)",
                    params![id, MAX_OPEN_INVITES],
                )?;
                tx.commit()?;
                let link = Invite {
                    room: id.clone(),
                    host: self.me.clone(),
                    nonce,
                    relay,
                    protocol: Some(PROTOCOL),
                    expires: Some(expires),
                    relays,
                }
                .link();
                Ok(json!({"room":id,"id":id,"link":link,"expires_at":expires}))
            }
            "join" => {
                let invite =
                    Invite::find_checked(req["link"].as_str().unwrap_or("")).map_err(|e| {
                        if e == InviteError::NeedsUpdate {
                            NEEDS_UPDATE
                        } else {
                            "invalid invite"
                        }
                    })?;
                if invite.host == self.me {
                    return Err("self join".into());
                }
                let id = &invite.room;
                // Opening the same link twice, or a fresh link for a room you
                // already asked to join, answers with where you stand.
                let known = self
                    .db
                    .query_row(
                        "SELECT state FROM rooms WHERE id=? AND host=?",
                        params![id, invite.host],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()?;
                let relays = invite
                    .relays
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()?;
                if let Some(state) = known {
                    // A fresh link from the same host also lets a declined
                    // or removed device ask again; it waits for approval.
                    let retry = matches!(state.as_str(), "pending" | "declined" | "removed");
                    if !retry {
                        return Ok(json!({"room":id,"id":id,"state":state}));
                    }
                    if invite.expired(now()) {
                        return Err(INVITE_EXPIRED.into());
                    }
                    self.db.execute(
                        "UPDATE rooms SET relay=?,state='pending',nonce=?,relays=?,seen=? WHERE id=? AND host=? AND state IN ('pending','declined','removed')",
                        params![invite.relay, invite.nonce, relays, now(), id, invite.host],
                    )?;
                    return Ok(json!({"room":id,"id":id,"state":"pending"}));
                }
                if invite.expired(now()) {
                    return Err(INVITE_EXPIRED.into());
                }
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
                if op != "approve" {
                    self.db.execute(
                        "DELETE FROM presence WHERE room=? AND device=?",
                        params![room, peer],
                    )?;
                }
                Ok(json!({"room":room,"member":peer,"state":state}))
            }
            "channels" => {
                let host: String =
                    self.db
                        .query_row("SELECT host FROM rooms WHERE id=?", [room], |r| r.get(0))?;
                let list = Self::channel_list(&self.db, room)?;
                Ok(
                    json!({"room":room,"owner":host==self.me,"version":list.version,
                    "channels":Self::channel_rows(&list)}),
                )
            }
            "channel_create" | "channel_rename" | "channel_archive" | "channel_move"
            | "channel_topic" | "pin" | "unpin" => self.channel_op(op, room, req),
            "pins" => self.pins(room, req),
            "send" => {
                let tx = self.db.transaction()?;
                let host: String = tx.query_row(
                    "SELECT host FROM rooms WHERE id=? AND state='open' AND (ends IS NULL OR ends>?)",
                    params![room, now()],
                    |r| r.get(0),
                )?;
                let delivered = host == self.me;
                // A reply stays in its question's channel; otherwise resolve
                // the requested channel (ID or name) against the known list.
                let channel = if let Some(parent) = req["reply_to"].as_str() {
                    Self::parent_channel(&tx, room, parent)?
                } else if let Some(key) = Self::channel_key(req)? {
                    let list = Self::channel_list(&tx, room)?;
                    Some(list.find(key).ok_or(Refused("unknown_channel"))?.id.clone())
                } else {
                    None
                }
                .filter(|c| c != room);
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
                    channel,
                };
                let signed = msg.sign(&self.key).ok_or("invalid message")?;
                Self::validate_post(&tx, &signed, room, &self.me)?;
                if signed.message.kind == "pigeon"
                    && tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM events WHERE room=? AND reply_to=? AND author=?
                         AND json_extract(packet,'$.message.kind')='human')",
                        params![room, signed.message.reply_to, self.me],
                        |r| r.get::<_, bool>(0),
                    )?
                {
                    // The owner already answered in person; never publish a draft.
                    return Err("answered by owner".into());
                }
                if signed.message.kind == "ask_status" {
                    // A restart between durable enqueue and updating the local
                    // request record must not duplicate a terminal receipt.
                    let previous: Option<String> = tx
                        .query_row(
                            "SELECT packet FROM events WHERE room=? AND reply_to=? AND author=?
                             AND json_extract(packet,'$.message.kind') IN ('pigeon','ask_status')",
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
            // `replied` marks a question this device already answered with a
            // human reply, so the owner daemon must not draft or publish one.
            "targeted_asks" => {
                let from = req["from"].as_u64().ok_or("invalid start")?;
                let through = req["through"].as_u64().ok_or("invalid end")?;
                let mut stmt = self.db.prepare(
                    "SELECT e.packet,EXISTS(SELECT 1 FROM events answer WHERE answer.room=e.room
                        AND answer.reply_to=e.id AND answer.author=?
                        AND json_extract(answer.packet,'$.message.kind')='human')
                     FROM events e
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
                for row in stmt.query_map(
                    params![self.me, room, self.me, self.me, from, through],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
                )? {
                    let (raw, replied) = row?;
                    let mut value = wire_value(&serde_json::from_str(&raw)?, &self.me, true)?;
                    value["replied"] = json!(replied);
                    values.push(value);
                }
                values.reverse();
                Ok(json!(values))
            }
            "search" => {
                use pigeon_core::search::{like, matches, terms};
                let terms = req["query"]
                    .as_str()
                    .and_then(terms)
                    .ok_or("invalid query")?;
                let limit = req["limit"].as_u64().unwrap_or(20).clamp(1, 50) as usize;
                let only = req["room"].as_str().filter(|r| *r != "local");
                if let Some(r) = only {
                    self.db
                        .query_row("SELECT 1 FROM rooms WHERE id=?", [r], |_| Ok(()))?;
                }
                let mut sql = String::from(
                    "SELECT e.packet,e.delivered,r.name FROM events e JOIN rooms r ON r.id=e.room
                     WHERE (?1 IS NULL OR e.room=?1)
                     AND json_extract(e.packet,'$.message.kind') IN ('human','pigeon')
                     AND NOT EXISTS(SELECT 1 FROM private_receipts WHERE seq=e.seq AND recipient!=?2)",
                );
                let mut args: Vec<rusqlite::types::Value> =
                    vec![only.map(str::to_owned).into(), self.me.clone().into()];
                // LIKE folds ASCII only; `matches` below makes the final call.
                for t in terms.iter().filter(|t| t.is_ascii()) {
                    sql.push_str(
                        " AND (json_extract(e.packet,'$.message.text') LIKE ? ESCAPE '\\'
                          OR json_extract(e.packet,'$.message.name') LIKE ? ESCAPE '\\')",
                    );
                    args.push(like(t).into());
                    args.push(like(t).into());
                }
                sql.push_str(" ORDER BY e.seq DESC");
                let mut stmt = self.db.prepare(&sql)?;
                let mut rows = stmt.query(rusqlite::params_from_iter(args))?;
                let mut values = Vec::new();
                while values.len() < limit {
                    let Some(row) = rows.next()? else { break };
                    let signed: Signed = serde_json::from_str(&row.get::<_, String>(0)?)?;
                    if !matches(&terms, &[&signed.message.text, &signed.message.name]) {
                        continue;
                    }
                    let delivered: i64 = row.get(1)?;
                    let mut value = wire_value(&signed, &self.me, delivered == 1)?;
                    if delivered < 0 {
                        value["failed"] = json!(true);
                    }
                    value["room_name"] = json!(row.get::<_, String>(2)?);
                    values.push(value);
                }
                Ok(json!(values))
            }
            "board_post" => {
                // The daemon passes text it built from the owner's share
                // rules. The member's own key signs it; it never enters chat.
                let text = req["text"].as_str().ok_or("text")?;
                let host: String = self.db.query_row(
                    "SELECT host FROM rooms WHERE id=? AND state='open' AND (ends IS NULL OR ends>?)",
                    params![room, now()],
                    |r| r.get(0),
                )?;
                let post = BoardPost {
                    room: room.to_owned(),
                    author: self.me.clone(),
                    name: self.name.clone(),
                    text: text.to_owned(),
                    at: now(),
                }
                .sign(&self.key)
                .ok_or(Refused("invalid_board"))?;
                let tx = self.db.transaction()?;
                if host == self.me {
                    let seq: u64 = tx.query_row(
                        "SELECT COALESCE(MAX(seq),0)+1 FROM boards WHERE room=?",
                        [room],
                        |r| r.get(0),
                    )?;
                    Self::store_board(&tx, seq, &post)?;
                } else {
                    tx.execute(
                        "INSERT OR REPLACE INTO board_out(room,packet) VALUES(?,?)",
                        params![room, serde_json::to_string(&post)?],
                    )?;
                }
                tx.commit()?;
                Ok(json!({"room":room,"at":post.board.at,"queued":host != self.me}))
            }
            "boards" => {
                // Teammates' newest posts, only from current native members.
                let mut stmt = self.db.prepare(
                    "SELECT b.packet,m.name FROM boards b JOIN members m
                     ON m.room=b.room AND m.device=b.author AND m.state='open' AND m.guest=0
                     WHERE b.room=? AND b.author!=? ORDER BY b.seq",
                )?;
                let mut rows = Vec::new();
                for row in stmt.query_map(params![room, self.me], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })? {
                    let (raw, name) = row?;
                    let post: SignedBoard = serde_json::from_str(&raw)?;
                    if post.verify(room) {
                        rows.push(json!({
                            "member": post.board.author,
                            "name": name,
                            "text": post.board.text,
                            "at": post.board.at,
                        }));
                    }
                }
                Ok(json!(rows))
            }
            "tail" => {
                let limit = req["limit"].as_u64().unwrap_or(50).clamp(1, 200);
                let channel = match Self::channel_key(req)? {
                    Some(key) => Self::channel_list(&self.db, room)?
                        .find(key)
                        .ok_or(Refused("unknown_channel"))?
                        .id
                        .clone(),
                    None => String::new(),
                };
                // An empty channel means every channel of the room. The
                // filter repeats the by_channel index expression verbatim.
                let filter = if channel.is_empty() {
                    "?4=''"
                } else {
                    "COALESCE(json_extract(packet,'$.message.channel'),room)=?4"
                };
                let mut stmt = self.db.prepare(&format!(
                    "SELECT packet,delivered FROM events WHERE room=?1 AND {filter}
                     AND NOT EXISTS(SELECT 1 FROM private_receipts WHERE seq=events.seq AND recipient!=?2)
                     ORDER BY seq DESC LIMIT ?3"
                ))?;
                let mut values = Vec::new();
                for row in stmt.query_map(params![room, self.me, limit, channel], |r| {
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
