//! Tags of entries.
//!
//! A tag exists while at least one entry carries it. Names that differ only
//! in the case of their letters are one tag; the comparison is done here and
//! not by SQLite, which knows the case of Latin letters only.

use clipit_core::{tag_name, Entry, Error, Result, Tag};
use rusqlite::{params, OptionalExtension, Transaction};

use crate::entries::entry_by_id;
use crate::{db_error, Store};

/// The most tags one entry may carry.
pub const MAX_TAGS: usize = 20;

impl Store {
    /// Every tag with the number of entries that carry it, by name.
    pub fn tags(&self) -> Result<Vec<Tag>> {
        let conn = self.reader()?;
        let mut statement = conn
            .prepare_cached(
                "SELECT t.id, t.name, COUNT(*) FROM tags t
                 JOIN entry_tags et ON et.tag_id = t.id
                 GROUP BY t.id ORDER BY t.key",
            )
            .map_err(db_error)?;
        let rows = statement
            .query_map([], |row| {
                Ok(Tag {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    count: row.get(2)?,
                })
            })
            .map_err(db_error)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_error)
    }

    /// Gives an entry exactly these tags. `None` when the entry is gone.
    pub fn set_tags(&self, id: i64, names: &[String]) -> Result<Option<Entry>> {
        {
            let mut conn = self.writer();
            let tx = conn.transaction().map_err(db_error)?;
            let exists: bool = tx
                .prepare_cached("SELECT EXISTS(SELECT 1 FROM entries WHERE id = ?1)")
                .and_then(|mut statement| statement.query_row([id], |row| row.get(0)))
                .map_err(db_error)?;
            if !exists {
                return Ok(None);
            }
            replace(&tx, id, names)?;
            drop_unused(&tx)?;
            tx.commit().map_err(db_error)?;
        }
        let conn = self.reader()?;
        entry_by_id(&conn, id)
    }

    /// Gives a tag another name. When a tag with that name exists already,
    /// the two become one.
    pub fn rename_tag(&self, id: i64, name: &str) -> Result<()> {
        let name = tag_name(name).ok_or_else(|| Error::new("emptyName"))?;
        let key = name.to_lowercase();
        let mut conn = self.writer();
        let tx = conn.transaction().map_err(db_error)?;
        let other: Option<i64> = tx
            .prepare_cached("SELECT id FROM tags WHERE key = ?1 AND id <> ?2")
            .and_then(|mut statement| {
                statement
                    .query_row(params![key, id], |row| row.get(0))
                    .optional()
            })
            .map_err(db_error)?;
        if let Some(other) = other {
            tx.execute(
                "INSERT OR IGNORE INTO entry_tags(entry_id, tag_id)
                 SELECT entry_id, ?1 FROM entry_tags WHERE tag_id = ?2",
                params![other, id],
            )
            .map_err(db_error)?;
            tx.execute("DELETE FROM tags WHERE id = ?1", [id])
                .map_err(db_error)?;
        } else {
            let changed = tx
                .execute(
                    "UPDATE tags SET name = ?1, key = ?2 WHERE id = ?3",
                    params![name, key, id],
                )
                .map_err(db_error)?;
            if changed == 0 {
                return Err(Error::new("notFound").with("id", id));
            }
        }
        tx.commit().map_err(db_error)
    }

    /// Takes a tag off every entry. Says whether there was such a tag.
    pub fn delete_tag(&self, id: i64) -> Result<bool> {
        let removed = self
            .writer()
            .execute("DELETE FROM tags WHERE id = ?1", [id])
            .map_err(db_error)?;
        Ok(removed == 1)
    }
}

/// Makes the tags of an entry exactly `names`: cleaned, without repeats.
pub(crate) fn replace(tx: &Transaction<'_>, entry: i64, names: &[String]) -> Result<()> {
    tx.prepare_cached("DELETE FROM entry_tags WHERE entry_id = ?1")
        .and_then(|mut statement| statement.execute([entry]))
        .map_err(db_error)?;
    let mut keys: Vec<String> = Vec::new();
    for name in names.iter().filter_map(|raw| tag_name(raw)) {
        let key = name.to_lowercase();
        if keys.contains(&key) || keys.len() == MAX_TAGS {
            continue;
        }
        tx.prepare_cached(
            "INSERT INTO tags(name, key) VALUES (?1, ?2) ON CONFLICT(key) DO NOTHING",
        )
        .and_then(|mut statement| statement.execute(params![name, key]))
        .map_err(db_error)?;
        tx.prepare_cached(
            "INSERT INTO entry_tags(entry_id, tag_id)
             SELECT ?1, id FROM tags WHERE key = ?2",
        )
        .and_then(|mut statement| statement.execute(params![entry, key]))
        .map_err(db_error)?;
        keys.push(key);
    }
    Ok(())
}

/// Removes the tags no entry carries any more.
pub(crate) fn drop_unused(tx: &Transaction<'_>) -> Result<()> {
    tx.prepare_cached("DELETE FROM tags WHERE id NOT IN (SELECT tag_id FROM entry_tags)")
        .and_then(|mut statement| statement.execute([]))
        .map(|_| ())
        .map_err(db_error)
}
