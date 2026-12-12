//! Explicit provenance for local demo rooms. Room names alone confer no access.
use super::*;

// Check provenance in the same transaction as either operation. Inconsistent
// or partially migrated peer metadata must never become a local preview.
fn preview_expiry(tx: &rusqlite::Transaction<'_>, room: Id) -> Result<u64> {
    if room == [0; 16] {
        return Err(Error::Invalid);
    }
    let expires: i64 = tx
        .query_row(
            "SELECT expires FROM rooms JOIN local_previews USING(room)
         WHERE room=?1 AND roster IS NULL AND owner_id IS NULL
         AND owner_key IS NULL AND roster_epoch IS NULL AND roster_clock IS NULL
         AND NOT EXISTS (SELECT 1 FROM redeemed_invites WHERE room=?1)",
            [room],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(Error::Unavailable)?;
    u64::try_from(expires).map_err(|_| Error::Database)
}

impl Store {
    pub fn create_local_preview(&mut self, room: Id, expires: u64, now: u64) -> Result<()> {
        if room == [0; 16] || expires <= now || expires - now > 3600 {
            return Err(Error::Invalid);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.execute(
            "INSERT INTO rooms(room,name,expires) VALUES(?,'Local preview',?) ON CONFLICT DO NOTHING",
            params![room, sql(expires)?],
        )? != 1 {
            return Err(Error::Conflict);
        }
        tx.execute("INSERT INTO local_previews(room) VALUES(?)", [room])?;
        tx.commit()?;
        Ok(())
    }

    /// Explicit local owner action, never IPC or a peer event. This is a logical
    /// removal, not a forensic wipe. Never infer preview status from a name.
    pub fn forget_local_preview(&mut self, room: Id, confirmation: Id) -> Result<()> {
        if room != confirmation || room == [0; 16] {
            return Err(Error::Invalid);
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        preview_expiry(&tx, room)?;
        // FTS5 external-content rows require the old text before the cascade
        // removes channels, messages, pending deliveries and the preview marker.
        tx.execute(
            "INSERT INTO lookup(lookup,rowid,body)
             SELECT 'delete',id,body FROM messages WHERE room=?",
            [room],
        )?;
        if tx.execute(
            "DELETE FROM rooms WHERE room=?1 AND room=?2
            AND roster IS NULL AND EXISTS(SELECT 1 FROM local_previews WHERE room=?1)",
            params![room, confirmation],
        )? != 1
        {
            return Err(Error::Conflict);
        }
        tx.commit()?;
        Ok(())
    }

    /// Use one consistent view of room scope, expiry, and the selected page.
    pub fn local_snapshot(&self, room: Id, channel: Id, now: u64) -> Result<(u64, Vec<Message>)> {
        let tx = self.0.unchecked_transaction()?;
        let expires = preview_expiry(&tx, room)?;
        if expires <= now
            || !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM channels WHERE room=? AND channel=?)",
                params![room, channel],
                |r| r.get::<_, bool>(0),
            )?
        {
            return Err(Error::Unavailable);
        }
        let rows = self.recent(room, channel, 50, now)?;
        tx.commit()?;
        Ok((expires, rows))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn partial_trust_records_block_both_snapshot_and_deletion() {
        let tmp = tempfile::tempdir().unwrap();
        let mut db = Store::open(&tmp.path().join("state")).unwrap();
        let channel = [1; 16];
        // Model inconsistent persisted metadata. A preview marker is not
        // sufficient if *any* evidence of peer enrollment remains.
        for (i, statement) in [
            "UPDATE rooms SET owner_id=zeroblob(16) WHERE room=?",
            "UPDATE rooms SET owner_key=zeroblob(32) WHERE room=?",
            "UPDATE rooms SET roster_epoch=1 WHERE room=?",
            "UPDATE rooms SET roster_clock=1 WHERE room=?",
            "UPDATE rooms SET roster=zeroblob(128) WHERE room=?",
            "INSERT INTO redeemed_invites(room,tag) VALUES(?,zeroblob(32))",
        ]
        .into_iter()
        .enumerate()
        {
            let room = [i as u8 + 1; 16];
            db.create_local_preview(room, 120, 100).unwrap();
            db.add_channel(room, channel, "general", 100).unwrap();
            assert!(db.local_snapshot(room, channel, 100).is_ok());
            db.0.execute(statement, [room]).unwrap();
            assert!(matches!(
                db.local_snapshot(room, channel, 100),
                Err(Error::Unavailable)
            ));
            assert_eq!(db.forget_local_preview(room, room), Err(Error::Unavailable));
        }
    }

    #[test]
    fn only_explicit_local_rooms_can_be_previewed() {
        let root = tempfile::tempdir().unwrap();
        let mut db = Store::open(&root.path().join("db")).unwrap();
        assert_eq!(
            db.create_local_preview([0; 16], 120, 100),
            Err(Error::Invalid)
        );
        db.create_room([1; 16], "Local preview", 120, 100).unwrap();
        db.add_channel([1; 16], [1; 16], "general", 100).unwrap();
        assert!(db.local_snapshot([1; 16], [1; 16], 100).is_err());
        assert!(db.create_local_preview([1; 16], 120, 100).is_err());
        db.create_local_preview([2; 16], 120, 100).unwrap();
        db.add_channel([2; 16], [1; 16], "general", 100).unwrap();
        assert_eq!(db.local_snapshot([2; 16], [1; 16], 100).unwrap().0, 120);
        assert!(db.local_snapshot([2; 16], [2; 16], 100).is_err());
        assert!(db.local_snapshot([2; 16], [1; 16], 120).is_err());
        db.purge_expired(120).unwrap();
        db.create_room([2; 16], "Local preview", 150, 120).unwrap();
        db.add_channel([2; 16], [1; 16], "general", 120).unwrap();
        assert!(db.local_snapshot([2; 16], [1; 16], 120).is_err());
    }
}

#[cfg(all(test, unix))]
mod deletion_tests {
    use super::*;
    const TARGET: Id = [8; 16];
    const OTHER: Id = [9; 16];
    const CH: Id = [1; 16];
    const DEST: Id = [2; 16];

    fn put(db: &mut Store, room: Id) -> Result<Receipt> {
        db.write(
            Entry {
                room,
                channel: CH,
                event: [3; 16],
                author: [4; 16],
                seq: 1,
                lamport: 1,
                body: "sample row",
                wire: b"fixture",
            },
            &[DEST],
            1,
        )
    }

    #[test]
    fn explicit_removal_is_scoped_atomic_and_survives_restart() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("db");
        let mut db = Store::open(&path).unwrap();
        for id in [TARGET, OTHER] {
            db.create_local_preview(id, 100, 1).unwrap();
            db.add_channel(id, CH, "general", 1).unwrap();
            put(&mut db, id).unwrap();
        }
        let mut second = Store::open(&path).unwrap();
        let intact = |db: &Store, room| {
            assert_eq!(db.recent(room, CH, 1, 1).unwrap().len(), 1);
            assert_eq!(db.search(room, CH, "sample", 1, 1).unwrap().len(), 1);
            assert_eq!(db.pending(room, DEST, 1, 1).unwrap().len(), 1);
        };
        assert_eq!(db.forget_local_preview(TARGET, OTHER), Err(Error::Invalid));
        db.0.execute_batch(
            "CREATE TRIGGER simulate_interrupt BEFORE DELETE ON rooms
            BEGIN SELECT RAISE(ABORT,'test only'); END",
        )
        .unwrap();
        assert_eq!(
            db.forget_local_preview(TARGET, TARGET),
            Err(Error::Database)
        );
        intact(&second, TARGET);
        db.0.execute_batch("DROP TRIGGER simulate_interrupt")
            .unwrap();
        db.forget_local_preview(TARGET, TARGET).unwrap();
        assert_eq!(
            second.forget_local_preview(TARGET, TARGET),
            Err(Error::Unavailable)
        );
        assert_eq!(put(&mut second, TARGET), Err(Error::Unavailable));
        drop((db, second));
        let db = Store::open(&path).unwrap();
        intact(&db, OTHER);
        for table in [
            "rooms",
            "local_previews",
            "messages",
            "channels",
            "deliveries",
        ] {
            let query = format!("SELECT count(*) FROM {table} WHERE room=?");
            assert_eq!(
                db.0.query_row(&query, [TARGET], |r| r.get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
        assert!(db.local_snapshot(TARGET, CH, 1).is_err());
        assert!(db.search(TARGET, CH, "sample", 1, 1).unwrap().is_empty());
        db.0.execute(
            "INSERT INTO lookup(lookup,rank) VALUES('integrity-check',1)",
            [],
        )
        .unwrap();
    }

    #[test]
    fn a_display_name_or_marker_alone_cannot_authorize_removal() {
        let root = tempfile::tempdir().unwrap();
        let mut db = Store::open(&root.path().join("db")).unwrap();
        db.create_room(TARGET, "Local preview", 100, 1).unwrap();
        assert_eq!(
            db.forget_local_preview(TARGET, TARGET),
            Err(Error::Unavailable)
        );
        db.create_local_preview(OTHER, 100, 1).unwrap();
        db.0.execute(
            "UPDATE rooms SET owner_id=zeroblob(16) WHERE room=?",
            [OTHER],
        )
        .unwrap();
        assert_eq!(
            db.forget_local_preview(OTHER, OTHER),
            Err(Error::Unavailable)
        );
        assert_eq!(
            db.0.query_row("SELECT count(*) FROM rooms", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            2
        );
    }
}
