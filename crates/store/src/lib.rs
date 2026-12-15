//! Private local storage. Only the trusted daemon may create/extend rooms,
//! select recipients and acknowledge authenticated peers. Never expose this
//! object to RPC. A receipt means committed to SQLite, not read by a person.
//! Keep the database under a trusted OS app-data parent; no encryption here.
#![forbid(unsafe_code)]

mod ack;
mod owner;
pub use owner::{NotifySettings, OwnerNote};
mod roster;
pub use roster::{Member, Roster, PAIR_WINDOW};

use pigeon_core::VerifiedEvent;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::path::Path;

pub type Id = [u8; 16];
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Unavailable,
    Conflict,
    Capacity,
    Permissions,
    Schema,
    Database,
}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Self::Database
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "store: {self:?}")
    }
}
impl std::error::Error for Error {}

#[derive(Debug, PartialEq, Eq)]
pub enum Receipt {
    Inserted,
    Duplicate,
}

pub struct Message {
    pub event_id: Id,
    pub author_id: Id,
    pub lamport: u64,
    pub body: String,
}
pub struct Pending {
    pub event_id: Id,
    pub wire: Vec<u8>,
}
pub struct Store(Connection);

fn sql(value: u64) -> Result<i64> {
    value.try_into().map_err(|_| Error::Invalid)
}
fn limit(value: usize) -> Result<i64> {
    if !(1..=100).contains(&value) {
        return Err(Error::Invalid);
    }
    Ok(value as i64)
}
fn label(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 128 && !s.chars().any(char::is_control)
}

#[cfg(unix)]
fn connect(dir: &Path) -> Result<Connection> {
    use rusqlite::OpenFlags;
    use std::fs::{self, OpenOptions};
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
    // SQLite NOFOLLOW rejects even OS aliases such as macOS /var -> /private/var.
    // Resolve only the caller-trusted parent, never the private directory itself.
    let leaf = dir.file_name().ok_or(Error::Permissions)?;
    let parent = dir
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let resolved = fs::canonicalize(parent)
        .map_err(|_| Error::Permissions)?
        .join(leaf);
    let dir = resolved.as_path();
    let private = |path: &Path, directory: bool| {
        let meta = fs::symlink_metadata(path).map_err(|_| Error::Permissions)?;
        if meta.uid() != rustix::process::geteuid().as_raw()
            || meta.mode() & 0o077 != 0
            || if directory {
                !meta.is_dir()
            } else {
                !meta.is_file() || meta.nlink() != 1
            }
        {
            return Err(Error::Permissions);
        }
        Ok(())
    };
    match fs::DirBuilder::new().mode(0o700).create(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(Error::Permissions),
        _ => (),
    }
    private(dir, true)?;
    let db = dir.join("pigeon.sqlite");
    match OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&db)
    {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(Error::Permissions),
        _ => (),
    }
    private(&db, false)?;
    for suffix in ["-wal", "-shm", "-journal"] {
        let path = dir.join(format!("pigeon.sqlite{suffix}"));
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            _ => private(&path, false)?,
        }
    }
    Ok(Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?)
}

// No permissive fallback on platforms without an audited ACL implementation.
#[cfg(not(unix))]
fn connect(_: &Path) -> Result<Connection> {
    Err(Error::Permissions)
}

fn live(db: &Connection, room: Id, now: u64) -> Result<()> {
    if !db.query_row(
        "SELECT EXISTS(SELECT 1 FROM rooms WHERE room=? AND expires>?)",
        params![room, sql(now)?],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(Error::Unavailable);
    }
    Ok(())
}

struct Entry<'a> {
    room: Id,
    channel: Id,
    event: Id,
    author: Id,
    seq: u64,
    lamport: u64,
    body: &'a str,
    wire: &'a [u8],
}

impl<'a> Entry<'a> {
    fn verified(event: &'a VerifiedEvent, wire: &'a [u8]) -> Self {
        let e = event.event();
        Self {
            room: e.room_id,
            channel: e.channel_id,
            event: e.event_id,
            author: e.author_id,
            seq: e.author_seq,
            lamport: e.lamport,
            body: &e.body,
            wire,
        }
    }
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        Self::initialize(connect(dir)?, false)
    }

    /// A distinct, unnamed SQLite connection for a disposable conversation.
    /// There is no path parameter, named shared cache, or disk fallback. A
    /// receipt here never provides crash persistence, restart or secure erasure.
    pub fn ephemeral() -> Result<Self> {
        Self::initialize(Connection::open_in_memory()?, true)
    }

    fn initialize(mut db: Connection, volatile: bool) -> Result<Self> {
        db.busy_timeout(std::time::Duration::from_secs(2))?;
        db.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON;
            PRAGMA synchronous=FULL; PRAGMA temp_store=MEMORY; PRAGMA secure_delete=ON;",
        )?;
        let (journal, expected) = if volatile {
            let temp: i64 = db.query_row("PRAGMA temp_store", [], |r| r.get(0))?;
            let path: String = db.query_row(
                "SELECT file FROM pragma_database_list WHERE name='main'",
                [],
                |r| r.get(0),
            )?;
            if temp != 2 || !path.is_empty() {
                return Err(Error::Permissions);
            }
            ("PRAGMA journal_mode=MEMORY", "memory")
        } else {
            ("PRAGMA journal_mode=WAL", "wal")
        };
        let mode: String = db.query_row(journal, [], |r| r.get(0))?;
        if mode != expected {
            return Err(Error::Database);
        }
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        match tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? {
            0 => {
                tx.execute_batch(include_str!("schema.sql"))?;
                tx.execute_batch(include_str!("roster.sql"))?;
            }
            1 => tx.execute_batch(include_str!("roster.sql"))?,
            2 => (),
            _ => return Err(Error::Schema),
        }
        tx.commit()?;
        Ok(Self(db))
    }
    pub fn create_room(&mut self, room: Id, name: &str, expires_at: u64, now: u64) -> Result<()> {
        if !label(name) || expires_at <= now || expires_at - now > 604800 {
            return Err(Error::Invalid);
        }
        if self.0.execute(
            "INSERT INTO rooms(room,name,expires) VALUES(?,?,?) ON CONFLICT DO NOTHING",
            params![room, name, sql(expires_at)?],
        )? == 0
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }
    pub fn add_channel(&mut self, room: Id, channel: Id, name: &str, now: u64) -> Result<()> {
        if !label(name) {
            return Err(Error::Invalid);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        live(&tx, room, now)?;
        if tx.execute(
            "INSERT INTO channels VALUES (?,?,?) ON CONFLICT DO NOTHING",
            params![room, channel, name],
        )? == 0
        {
            return Err(Error::Conflict);
        }
        tx.commit()?;
        Ok(())
    }
    pub fn persist(&mut self, event: &VerifiedEvent, now: u64) -> Result<Receipt> {
        self.enqueue(event, &[], now)
    }
    /// Only pass current authorized recipients. Retrying an existing event never
    /// changes its original audience or recreates already acknowledged deliveries.
    pub fn enqueue(&mut self, event: &VerifiedEvent, peers: &[Id], now: u64) -> Result<Receipt> {
        if now < event.lease().issued_at || now >= event.lease().expires_at {
            return Err(Error::Unavailable);
        }
        self.write(Entry::verified(event, &event.encode()), peers, now)
    }
    fn write(&mut self, e: Entry<'_>, peers: &[Id], now: u64) -> Result<Receipt> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        Self::write_and_commit(tx, e, peers, now)
    }
    // Consumes the transaction: no caller can obtain a receipt until COMMIT.
    fn write_and_commit(
        tx: rusqlite::Transaction<'_>,
        e: Entry<'_>,
        peers: &[Id],
        now: u64,
    ) -> Result<Receipt> {
        if peers.len() > 10
            || peers
                .iter()
                .enumerate()
                .any(|(i, p)| peers[..i].contains(p))
            || e.body.is_empty()
            || e.body.len() > 32768
            || e.wire.is_empty()
            || e.wire.len() > 65536
        {
            return Err(Error::Invalid);
        }
        live(&tx, e.room, now)?;
        if let Some(roster) = roster::load_active(&tx, e.room, now)? {
            roster.authorize(&e, peers, now)?;
            roster::observe(&tx, e.room, now)?;
        }
        let existing = tx
            .query_row(
                "SELECT wire FROM messages WHERE room=? AND event=?",
                params![e.room, e.event],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional()?;
        if let Some(wire) = existing {
            if wire != e.wire {
                return Err(Error::Conflict);
            }
            tx.commit()?;
            return Ok(Receipt::Duplicate);
        }
        if !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM channels WHERE room=? AND channel=?)",
            params![e.room, e.channel],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(Error::Unavailable);
        }
        if tx.execute("UPDATE rooms SET n=n+1,bytes=bytes+?1 WHERE room=?2 AND n<50000 AND bytes+?1<=67108864",params![e.wire.len() as i64,e.room])?==0 {return Err(Error::Capacity)}
        if tx.execute("INSERT INTO messages(room,channel,event,author,seq,lamport,body,wire) VALUES(?,?,?,?,?,?,?,?) ON CONFLICT DO NOTHING",params![e.room,e.channel,e.event,e.author,sql(e.seq)?,sql(e.lamport)?,e.body,e.wire])?==0 {return Err(Error::Conflict)}
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO lookup(rowid,body) VALUES (?,?)",
            params![id, e.body],
        )?;
        for peer in peers {
            tx.execute(
                "INSERT INTO deliveries VALUES(?,?,?)",
                params![e.room, peer, e.event],
            )?;
        }
        tx.commit()?;
        Ok(Receipt::Inserted)
    }
    /// Recheck membership before sending; persisted destinations are not grants.
    pub fn pending(&self, room: Id, peer: Id, count: usize, now: u64) -> Result<Vec<Pending>> {
        // Use one WAL snapshot for the queue page and its authorization.
        // Expired rooms return an empty page as before; expired *leases*
        // leave the queue untouched and report Unavailable, not success.
        let tx = self.0.unchecked_transaction()?;
        let mut st=tx.prepare("SELECT m.event,m.wire FROM deliveries d JOIN messages m USING(room,event)
            JOIN rooms r USING(room) WHERE d.room=? AND d.peer=? AND r.expires>? ORDER BY d.rowid LIMIT ?")?;
        let rows = st.query_map(params![room, peer, sql(now)?, limit(count)?], |r| {
            Ok(Pending {
                event_id: r.get(0)?,
                wire: r.get(1)?,
            })
        })?;
        let page = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        if !page.is_empty()
            && roster::load_active(&tx, room, now)?.is_some_and(|r| r.lease(peer).is_none())
        {
            return Err(Error::Unavailable);
        }
        Ok(page)
    }
    /// Most recent page in ascending stable timeline order.
    pub fn recent(&self, room: Id, channel: Id, count: usize, now: u64) -> Result<Vec<Message>> {
        self.read(room, channel, None, count, now)
    }
    /// Literal phrase search; user input cannot supply FTS operators.
    pub fn search(
        &self,
        room: Id,
        channel: Id,
        query: &str,
        count: usize,
        now: u64,
    ) -> Result<Vec<Message>> {
        if !label(query) || !query.chars().any(char::is_alphanumeric) {
            return Err(Error::Invalid);
        }
        self.read(room, channel, Some(query), count, now)
    }
    fn read(
        &self,
        room: Id,
        channel: Id,
        query: Option<&str>,
        count: usize,
        now: u64,
    ) -> Result<Vec<Message>> {
        let mut stmt = String::from(
            "SELECT event,author,lamport,body FROM messages JOIN rooms USING(room)
            WHERE room=?1 AND channel=?2 AND expires>?3",
        );
        let phrase = query.map(|s| format!("\"{}\"", s.replace('"', "\"\"")));
        if phrase.is_some() {
            stmt.push_str(" AND id IN (SELECT rowid FROM lookup WHERE lookup MATCH ?5)")
        }
        stmt.push_str(" ORDER BY lamport DESC,author DESC,event DESC LIMIT ?4");
        let mut st = self.0.prepare(&stmt)?;
        let n = limit(count)?;
        let time = sql(now)?;
        let mut args: Vec<&dyn rusqlite::ToSql> = vec![&room, &channel, &time, &n];
        if let Some(ref q) = phrase {
            args.push(q)
        }
        let mut rows = st
            .query_map(args.as_slice(), |r| {
                Ok(Message {
                    event_id: r.get(0)?,
                    author_id: r.get(1)?,
                    lamport: {
                        let value: i64 = r.get(2)?;
                        u64::try_from(value)
                            .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(2, value))?
                    },
                    body: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.reverse();
        Ok(rows)
    }
    /// Call on startup and from an independent expiry timer. Removes live rows,
    /// not forensic remnants in storage, backups or copies on other devices.
    pub fn purge_expired(&mut self, now: u64) -> Result<usize> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("INSERT INTO lookup(lookup,rowid,body) SELECT 'delete',id,body FROM messages JOIN rooms USING(room) WHERE expires<=?",[sql(now)?])?;
        let count = tx.execute("DELETE FROM rooms WHERE expires<=?", [sql(now)?])?;
        tx.commit()?;
        Ok(count)
    }
}

mod preview;

#[cfg(all(test, unix))]
mod tests;

#[test]
fn volatile_rooms_have_no_filename_or_shared_cache() {
    let mut a = Store::ephemeral().unwrap();
    let mut b = Store::ephemeral().unwrap();
    for store in [&mut a, &mut b] {
        store.create_room([1; 16], "Private", 900, 1).unwrap();
        store.add_channel([1; 16], [2; 16], "general", 1).unwrap();
        let paths: i64 = store
            .0
            .query_row(
                "SELECT count(*) FROM pragma_database_list WHERE file != ''",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(paths, 0);
    }
    assert_eq!(a.purge_expired(900).unwrap(), 1);
    assert_eq!(b.purge_expired(900).unwrap(), 1);
    drop(a);
    assert_eq!(Store::ephemeral().unwrap().purge_expired(900).unwrap(), 0);
}
