//! Local-only scratch room. It has no peer or signed membership: keeping it
//! separate prevents an unverified local note entering any network outbox.
use super::{label, limit, sql, Error, Result, Store};
use rusqlite::params;
use std::path::Path;

pub struct OwnerNote {
    pub id: i64,
    pub name: String,
    pub text: String,
    pub at: u64,
}
impl Store {
    pub fn owner_store(dir: &Path) -> Result<Self> {
        let store = Self::open(dir)?;
        store.0.execute_batch(
            "CREATE TABLE IF NOT EXISTS owner_profile(
                singleton INTEGER PRIMARY KEY CHECK(singleton=1), name TEXT NOT NULL
             ) STRICT;
             INSERT OR IGNORE INTO owner_profile VALUES(1,'');
             CREATE TABLE IF NOT EXISTS owner_notes(
                id INTEGER PRIMARY KEY, name TEXT NOT NULL, body TEXT NOT NULL,
                at INTEGER NOT NULL
             ) STRICT;",
        )?;
        Ok(store)
    }
    pub fn owner_name(&self) -> Result<String> {
        Ok(self.0.query_row(
            "SELECT name FROM owner_profile WHERE singleton=1",
            [],
            |row| row.get(0),
        )?)
    }
    pub fn set_owner_name(&mut self, name: &str) -> Result<()> {
        if !label(name)
            || name.trim() != name
            || name.chars().count() > 48
            || name
                .chars()
                .any(|c| matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        {
            return Err(Error::Invalid);
        }
        self.0
            .execute("UPDATE owner_profile SET name=? WHERE singleton=1", [name])?;
        Ok(())
    }
    pub fn save_owner_note(&mut self, text: &str, at: u64) -> Result<OwnerNote> {
        if text.trim().is_empty()
            || text.len() > pigeon_core::MAX_TEXT
            || text
                .chars()
                .any(|c| c.is_control() && c != '\n' && c != '\t')
        {
            return Err(Error::Invalid);
        }
        let name = self.owner_name()?;
        self.0.execute(
            "INSERT INTO owner_notes(name,body,at) VALUES(?,?,?)",
            params![name, text, sql(at)?],
        )?;
        Ok(OwnerNote {
            id: self.0.last_insert_rowid(),
            name,
            text: text.to_owned(),
            at,
        })
    }
    pub fn owner_notes(&self, n: usize, after: Option<i64>) -> Result<Vec<OwnerNote>> {
        let statement = if after.is_some() {
            "SELECT id,name,body,at FROM owner_notes WHERE id>?1 ORDER BY id LIMIT ?2"
        } else {
            "SELECT * FROM (SELECT id,name,body,at FROM owner_notes WHERE id>?1 ORDER BY id DESC LIMIT ?2) ORDER BY id"
        };
        let mut q = self.0.prepare(statement)?;
        let rows = q
            .query_map(params![after.unwrap_or(0), limit(n)?], |row| {
                Ok(OwnerNote {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    text: row.get(2)?,
                    at: row
                        .get::<_, i64>(3)?
                        .try_into()
                        .map_err(|_| rusqlite::Error::InvalidQuery)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }
}
impl Store {
    /// Notes whose text or author name holds every term, newest first. Terms
    /// come from `pigeon_core::search::terms`.
    pub fn search_owner_notes(&self, terms: &[String], n: usize) -> Result<Vec<OwnerNote>> {
        use pigeon_core::search::{like, matches};
        let n = limit(n)? as usize;
        let mut sql = String::from("SELECT id,name,body,at FROM owner_notes WHERE 1");
        let mut args = Vec::new();
        // LIKE folds ASCII only, so it narrows by the ASCII terms and the
        // full check below handles the rest.
        for t in terms.iter().filter(|t| t.is_ascii()) {
            sql.push_str(" AND (body LIKE ? ESCAPE '\\' OR name LIKE ? ESCAPE '\\')");
            args.push(like(t));
            args.push(like(t));
        }
        sql.push_str(" ORDER BY id DESC");
        let mut q = self.0.prepare(&sql)?;
        let mut rows = q.query(rusqlite::params_from_iter(args.iter()))?;
        let mut out = Vec::new();
        while out.len() < n {
            let Some(row) = rows.next()? else { break };
            let note = OwnerNote {
                id: row.get(0)?,
                name: row.get(1)?,
                text: row.get(2)?,
                at: row
                    .get::<_, i64>(3)?
                    .try_into()
                    .map_err(|_| rusqlite::Error::InvalidQuery)?,
            };
            if matches(terms, &[&note.text, &note.name]) {
                out.push(note);
            }
        }
        Ok(out)
    }
}
#[cfg(all(unix, test))]
mod tests {
    use super::*;
    #[test]
    fn local_notes_survive_a_restart_and_are_read_in_order() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("data");
        let mut db = Store::owner_store(&dir).unwrap();
        assert!(db.set_owner_name("a\nb").is_err());
        db.set_owner_name("Ana").unwrap();
        let a = db.save_owner_note("one", 10).unwrap();
        db.save_owner_note("two", 11).unwrap();
        db.save_owner_note("three", 11).unwrap();
        drop(db);
        let db = Store::owner_store(&dir).unwrap();
        assert_eq!(db.owner_name().unwrap(), "Ana");
        assert_eq!(db.owner_notes(2, None).unwrap()[0].text, "two");
        assert_eq!(db.owner_notes(2, Some(a.id)).unwrap()[1].at, 11);
        assert!(db.owner_notes(0, None).is_err());
    }
    #[test]
    fn note_search_needs_every_word_and_ignores_case() {
        let tmp = tempfile::tempdir().unwrap();
        let mut db = Store::owner_store(&tmp.path().join("data")).unwrap();
        db.set_owner_name("Mira").unwrap();
        for (i, text) in [
            "Lunch on Friday",
            "friday standup",
            "50% off_today",
            "Rendez-vous à l'ÉCOLE",
        ]
        .iter()
        .enumerate()
        {
            db.save_owner_note(text, 10 + i as u64).unwrap();
        }
        let find = |q: &str| -> Vec<String> {
            let terms = pigeon_core::search::terms(q).unwrap();
            db.search_owner_notes(&terms, 20)
                .unwrap()
                .into_iter()
                .map(|n| n.text)
                .collect()
        };
        assert_eq!(find("FRIDAY"), ["friday standup", "Lunch on Friday"]);
        assert_eq!(find("friday lunch"), ["Lunch on Friday"]);
        assert_eq!(find("mira standup"), ["friday standup"]);
        assert_eq!(find("50%"), ["50% off_today"]);
        assert!(find("5_%").is_empty());
        assert_eq!(find("école"), ["Rendez-vous à l'ÉCOLE"]);
        assert!(find("nothing").is_empty());
        let terms = pigeon_core::search::terms("friday").unwrap();
        assert_eq!(db.search_owner_notes(&terms, 1).unwrap().len(), 1);
        assert!(db.search_owner_notes(&terms, 0).is_err());
    }
}
