//! Explicit provenance for local demo rooms. Room names alone confer no access.
use super::*;

impl Store {
    pub fn create_local_preview(&mut self, room: Id, expires: u64, now: u64) -> Result<()> {
        if expires <= now || expires - now > 3600 {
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

    /// Use one consistent view of room scope, expiry, and the selected page.
    pub fn local_snapshot(&self, room: Id, channel: Id, now: u64) -> Result<(u64, Vec<Message>)> {
        let tx = self.0.unchecked_transaction()?;
        let expires: i64 = tx.query_row(
            "SELECT expires FROM rooms JOIN local_previews USING(room) JOIN channels USING(room)
             WHERE room=?1 AND channel=?2 AND expires>?3 AND roster IS NULL",
            params![room, channel, sql(now)?], |r| r.get(0)
        ).optional()?.ok_or(Error::Unavailable)?;
        let rows = self.recent(room, channel, 50, now)?;
        tx.commit()?;
        Ok((u64::try_from(expires).map_err(|_| Error::Database)?, rows))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn only_explicit_local_rooms_can_be_previewed() {
        let root = tempfile::tempdir().unwrap();
        let mut db = Store::open(&root.path().join("db")).unwrap();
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
