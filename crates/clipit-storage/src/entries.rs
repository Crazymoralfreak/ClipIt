//! Entries of the history: keeping, changing and removing them, and the
//! files of their pictures.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use clipit_core::{ContentKind, Entry, Error, NewEntry, Result, SecretKind};
use rusqlite::{params, Connection, OptionalExtension, Transaction};

use crate::{bad_column, db_error, tags, Store};

/// The folder of small copies of pictures, inside the folder of the pictures.
const THUMBS_DIR: &str = "thumbs";

/// What separates the names of tags in one column of a row.
pub(crate) const TAG_SEPARATOR: char = '\u{1f}';

/// Columns of an entry in the order [`row_to_entry`] reads them. The table
/// has the name `e` in every query.
const COLUMNS: [&str; 17] = [
    "e.id",
    "e.kind",
    "e.text",
    "e.preview",
    "e.hash",
    "e.source_app",
    "e.language",
    "e.pinned",
    "e.secret",
    "e.masked",
    "e.uses",
    "e.size_bytes",
    "e.created_at",
    "e.used_at",
    "e.image_path",
    "(e.html <> '' OR e.rtf <> '')",
    "(SELECT group_concat(t.name, char(31)) FROM entry_tags et
      JOIN tags t ON t.id = et.tag_id WHERE et.entry_id = e.id)",
];

/// Where the text is among [`COLUMNS`].
pub(crate) const TEXT_COLUMN: usize = 2;
pub(crate) const PREVIEW_COLUMN: usize = 3;
pub(crate) const MASKED_COLUMN: usize = 9;

/// The columns of an entry for a `SELECT`. A list does not need the whole
/// text of every row: without `full` the text comes back empty.
pub(crate) fn columns(full: bool) -> String {
    let mut names = COLUMNS;
    if !full {
        names[TEXT_COLUMN] = "''";
    }
    names.join(", ")
}

/// How an entry was used where it came from, for an entry that is imported.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Origin {
    pub created_at: i64,
    pub used_at: i64,
    pub uses: u32,
    pub pinned: bool,
    pub tags: Vec<String>,
}

/// How much of the history is taken. A picture counts as its file, a text
/// as its characters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub entries: u64,
    pub bytes: u64,
    /// The part of both that is pinned and is never removed to make room.
    pub pinned_entries: u64,
    pub pinned_bytes: u64,
}

impl Store {
    /// Inserts a new entry, or bumps an existing one with the same hash to
    /// the top. The flag says whether the entry was already there.
    pub fn upsert(&self, entry: NewEntry, now_ms: i64) -> Result<(Entry, bool)> {
        let image_path = self.write_blob(&entry)?;
        let (id, existed) = {
            let mut conn = self.writer();
            let tx = conn.transaction().map_err(db_error)?;
            let found = id_by_hash(&tx, &entry.hash)?;
            let id = if let Some(id) = found {
                // A program may offer formatting the first copy came without.
                tx.prepare_cached(
                    "UPDATE entries SET used_at = ?1, created_at = ?1, uses = uses + 1,
                        source_app = CASE WHEN ?2 = '' THEN source_app ELSE ?2 END,
                        html = CASE WHEN ?3 = '' THEN html ELSE ?3 END,
                        rtf = CASE WHEN ?4 = '' THEN rtf ELSE ?4 END
                     WHERE id = ?5",
                )
                .and_then(|mut statement| {
                    statement.execute(params![now_ms, entry.source_app, entry.html, entry.rtf, id])
                })
                .map_err(db_error)?;
                id
            } else {
                let origin = Origin {
                    created_at: now_ms,
                    used_at: now_ms,
                    ..Origin::default()
                };
                insert(&tx, &entry, image_path.as_deref(), &origin)?
            };
            tx.commit().map_err(db_error)?;
            (id, found.is_some())
        };
        let stored = self
            .get(id)?
            .ok_or_else(|| Error::new("notFound").with("id", id))?;
        Ok((stored, existed))
    }

    /// Adds an entry from an exported file with the times, the pin and the
    /// tags it had. An entry that is already in the history is left as it
    /// is; the answer says whether the entry was added.
    pub fn import(&self, entry: &NewEntry, origin: &Origin) -> Result<bool> {
        let image_path = self.write_blob(entry)?;
        let mut conn = self.writer();
        let tx = conn.transaction().map_err(db_error)?;
        if id_by_hash(&tx, &entry.hash)?.is_some() {
            return Ok(false);
        }
        let id = insert(&tx, entry, image_path.as_deref(), origin)?;
        tags::replace(&tx, id, &origin.tags)?;
        tx.commit().map_err(db_error)?;
        Ok(true)
    }

    /// The entry with its whole text.
    pub fn get(&self, id: i64) -> Result<Option<Entry>> {
        let conn = self.reader()?;
        entry_by_id(&conn, id)
    }

    /// The formatted forms of an entry: the HTML fragment and the RTF
    /// document. Either may be empty.
    pub fn forms(&self, id: i64) -> Result<Option<(String, String)>> {
        self.reader()?
            .prepare_cached("SELECT html, rtf FROM entries WHERE id = ?1")
            .and_then(|mut statement| {
                statement
                    .query_row([id], |row| Ok((row.get(0)?, row.get(1)?)))
                    .optional()
            })
            .map_err(db_error)
    }

    pub fn delete(&self, id: i64) -> Result<bool> {
        Ok(self.delete_many(&[id])? == 1)
    }

    /// Removes entries with their words in the index, their tags and the
    /// pictures no other entry uses. Says how many were there to remove.
    ///
    /// The text of what the user removes is gone from the files of the
    /// database when this returns, not only from the lists. The index of
    /// words may name separate words of an ordinary text until its next
    /// merge; a secret under a mask was never in that index.
    pub fn delete_many(&self, ids: &[i64]) -> Result<u64> {
        self.remove(ids, true)
    }

    /// Removes entries. The pages they were on are overwritten as they are
    /// freed; the old pages in the write-ahead log are wiped at once when
    /// `wipe` is asked for or a secret was among the entries, and with the
    /// next turn of the log otherwise.
    fn remove(&self, ids: &[i64], wipe: bool) -> Result<u64> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut removed = 0_u64;
        let mut secret_removed = false;
        let mut orphans = Vec::new();
        {
            let mut conn = self.writer();
            let tx = conn.transaction().map_err(db_error)?;
            let mut pictures = BTreeSet::new();
            {
                let mut find = tx
                    .prepare_cached(
                        "SELECT image_path, masked OR secret <> 'none'
                         FROM entries WHERE id = ?1",
                    )
                    .map_err(db_error)?;
                let mut drop_words = tx
                    .prepare_cached("DELETE FROM entries_fts WHERE rowid = ?1")
                    .map_err(db_error)?;
                let mut drop_row = tx
                    .prepare_cached("DELETE FROM entries WHERE id = ?1")
                    .map_err(db_error)?;
                for id in ids {
                    let found = find
                        .query_row([id], |row| {
                            Ok((row.get::<_, Option<String>>(0)?, row.get::<_, bool>(1)?))
                        })
                        .optional()
                        .map_err(db_error)?;
                    let Some((picture, secret)) = found else {
                        continue;
                    };
                    drop_words.execute([id]).map_err(db_error)?;
                    drop_row.execute([id]).map_err(db_error)?;
                    removed += 1;
                    secret_removed |= secret;
                    pictures.extend(picture);
                }
                let mut in_use = tx
                    .prepare_cached("SELECT EXISTS(SELECT 1 FROM entries WHERE image_path = ?1)")
                    .map_err(db_error)?;
                for picture in pictures {
                    let used: bool = in_use
                        .query_row([&picture], |row| row.get(0))
                        .map_err(db_error)?;
                    if !used {
                        orphans.push(picture);
                    }
                }
            }
            tags::drop_unused(&tx)?;
            tx.commit().map_err(db_error)?;
            if removed > 0 && (wipe || secret_removed) {
                // Moves everything from the log into the database, where
                // the freed pages are zeroes, and cuts the log to nothing.
                // A reader in the middle of a query keeps the log busy:
                // then the log is wiped by the next removal or restart.
                conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
                    .map_err(db_error)?;
            }
        }
        for picture in orphans {
            let _ = fs::remove_file(self.blob_path(&picture));
            self.remove_thumbs(&picture);
        }
        Ok(removed)
    }

    pub fn pin(&self, id: i64, pinned: bool) -> Result<Option<Entry>> {
        let changed = self
            .writer()
            .prepare_cached("UPDATE entries SET pinned = ?1 WHERE id = ?2")
            .and_then(|mut statement| statement.execute(params![pinned, id]))
            .map_err(db_error)?;
        if changed == 0 {
            return Ok(None);
        }
        self.get(id)
    }

    /// Marks the entry as used now: it moves to the top of the list.
    pub fn touch_used(&self, id: i64, now_ms: i64) -> Result<Option<Entry>> {
        let changed = self
            .writer()
            .prepare_cached("UPDATE entries SET used_at = ?1, uses = uses + 1 WHERE id = ?2")
            .and_then(|mut statement| statement.execute(params![now_ms, id]))
            .map_err(db_error)?;
        if changed == 0 {
            return Ok(None);
        }
        self.get(id)
    }

    /// The entries that were copied or used last, pinned or not, the latest
    /// first. Without `full` the text of every row comes back empty.
    pub fn recent(&self, limit: u32, full: bool) -> Result<Vec<Entry>> {
        let conn = self.reader()?;
        let mut statement = conn
            .prepare_cached(&format!(
                "SELECT {} FROM entries e ORDER BY e.used_at DESC, e.id DESC LIMIT ?1",
                columns(full)
            ))
            .map_err(db_error)?;
        let rows = statement
            .query_map([limit], row_to_entry)
            .map_err(db_error)?;
        rows.collect::<rusqlite::Result<Vec<Entry>>>()
            .map_err(db_error)
    }

    pub fn count(&self) -> Result<u64> {
        let count: i64 = self
            .reader()?
            .prepare_cached("SELECT COUNT(*) FROM entries")
            .and_then(|mut statement| statement.query_row([], |row| row.get(0)))
            .map_err(db_error)?;
        Ok(count as u64)
    }

    /// The entries ClipIt recognised something sensitive in, with what it was.
    pub fn secrets(&self) -> Result<Vec<(i64, SecretKind)>> {
        let conn = self.reader()?;
        let mut statement = conn
            .prepare_cached("SELECT id, secret FROM entries WHERE secret <> 'none'")
            .map_err(db_error)?;
        let rows = statement
            .query_map([], |row| {
                let name: String = row.get(1)?;
                let kind =
                    SecretKind::parse(&name).ok_or_else(|| bad_column(1, "secret", &name))?;
                Ok((row.get(0)?, kind))
            })
            .map_err(db_error)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_error)
    }

    /// How many entries are kept and how much they take. One pass over an
    /// index that holds everything asked for; the texts are not read.
    pub fn usage(&self) -> Result<Usage> {
        self.reader()?
            .prepare_cached(
                "SELECT COUNT(*), COALESCE(SUM(size_bytes), 0), COALESCE(SUM(pinned), 0),
                        COALESCE(SUM(CASE WHEN pinned THEN size_bytes ELSE 0 END), 0)
                 FROM entries",
            )
            .and_then(|mut statement| {
                statement.query_row([], |row| {
                    Ok(Usage {
                        entries: row.get::<_, i64>(0)? as u64,
                        bytes: row.get::<_, i64>(1)? as u64,
                        pinned_entries: row.get::<_, i64>(2)? as u64,
                        pinned_bytes: row.get::<_, i64>(3)? as u64,
                    })
                })
            })
            .map_err(db_error)
    }

    /// Whether an entry with this content is kept already.
    pub fn knows(&self, hash: &str) -> Result<bool> {
        Ok(id_by_hash(&*self.reader()?, hash)?.is_some())
    }

    /// Deletes the unpinned entries that were last used before `cutoff_ms`.
    pub fn purge_older(&self, cutoff_ms: i64) -> Result<u64> {
        let ids = self.ids(
            "SELECT id FROM entries WHERE pinned = 0 AND used_at < ?1",
            [cutoff_ms],
        )?;
        self.remove(&ids, false)
    }

    /// Removes the oldest unpinned entries until `entries` of them are gone
    /// and `bytes` of their size with them. Fewer go when there are fewer:
    /// a pinned entry is never removed. Says how many were removed.
    pub fn free(&self, entries: u64, bytes: u64) -> Result<u64> {
        if entries == 0 && bytes == 0 {
            return Ok(0);
        }
        let doomed: Vec<i64> = {
            let conn = self.reader()?;
            let mut statement = conn
                .prepare_cached(
                    "SELECT id, size_bytes FROM entries WHERE pinned = 0
                     ORDER BY used_at ASC, id ASC",
                )
                .map_err(db_error)?;
            let mut rows = statement.query([]).map_err(db_error)?;
            let mut doomed = Vec::new();
            let mut freed = 0_u64;
            // The rows are read one by one: only the ones that go are looked at.
            while (doomed.len() as u64) < entries || freed < bytes {
                let Some(row) = rows.next().map_err(db_error)? else {
                    break;
                };
                doomed.push(row.get(0).map_err(db_error)?);
                freed += row.get::<_, i64>(1).map_err(db_error)? as u64;
            }
            doomed
        };
        self.remove(&doomed, false)
    }

    /// Removes every entry that is not pinned.
    pub fn clear_unpinned(&self) -> Result<u64> {
        let ids = self.ids("SELECT id FROM entries WHERE pinned = 0", [])?;
        self.delete_many(&ids)
    }

    /// How much room the pictures take on the disk, without their small copies.
    pub fn blobs_bytes(&self) -> Result<u64> {
        dir_size(&self.blobs_dir)
    }

    /// The file of a picture, by the name an entry keeps in `image_path`.
    pub fn blob_path(&self, relative: &str) -> PathBuf {
        self.blobs_dir.join(relative)
    }

    /// Where the small copy of a picture is kept: `thumbs/<name>-<side>.png`.
    /// The engine makes the copy; it is removed here together with the picture.
    pub fn thumb_path(&self, relative: &str, side: u32) -> PathBuf {
        self.blobs_dir
            .join(THUMBS_DIR)
            .join(format!("{}-{side}.png", blob_stem(relative)))
    }

    fn write_blob(&self, entry: &NewEntry) -> Result<Option<String>> {
        let Some(bytes) = entry.image_bytes.as_ref().filter(|bytes| !bytes.is_empty()) else {
            return Ok(None);
        };
        let ext = entry
            .image_ext
            .as_deref()
            .unwrap_or("png")
            .trim_start_matches('.');
        let name = format!("{}.{}", entry.hash, ext);
        let path = self.blobs_dir.join(&name);
        if !path.exists() {
            fs::write(&path, bytes)?;
        }
        Ok(Some(name))
    }

    /// Removes every small copy of a picture, whatever its size.
    fn remove_thumbs(&self, relative: &str) {
        let prefix = format!("{}-", blob_stem(relative));
        let Ok(files) = fs::read_dir(self.blobs_dir.join(THUMBS_DIR)) else {
            return;
        };
        for file in files.flatten() {
            if file.file_name().to_string_lossy().starts_with(&prefix) {
                let _ = fs::remove_file(file.path());
            }
        }
    }

    fn ids(&self, sql: &str, params: impl rusqlite::Params) -> Result<Vec<i64>> {
        let conn = self.reader()?;
        let mut statement = conn.prepare_cached(sql).map_err(db_error)?;
        let rows = statement
            .query_map(params, |row| row.get(0))
            .map_err(db_error)?;
        rows.collect::<rusqlite::Result<_>>().map_err(db_error)
    }
}

pub(crate) fn entry_by_id(conn: &Connection, id: i64) -> Result<Option<Entry>> {
    conn.prepare_cached(&format!(
        "SELECT {} FROM entries e WHERE e.id = ?1",
        columns(true)
    ))
    .and_then(|mut statement| statement.query_row([id], row_to_entry).optional())
    .map_err(db_error)
}

fn id_by_hash(conn: &Connection, hash: &str) -> Result<Option<i64>> {
    conn.prepare_cached("SELECT id FROM entries WHERE hash = ?1")
        .and_then(|mut statement| statement.query_row([hash], |row| row.get(0)).optional())
        .map_err(db_error)
}

fn insert(
    tx: &Transaction<'_>,
    entry: &NewEntry,
    image_path: Option<&str>,
    origin: &Origin,
) -> Result<i64> {
    tx.prepare_cached(
        "INSERT INTO entries (
            kind, text, preview, hash, source_app, language, pinned, secret, masked,
            uses, size_bytes, created_at, used_at, image_path, html, rtf
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
    )
    .and_then(|mut statement| {
        statement.execute(params![
            entry.kind.as_str(),
            entry.text,
            entry.preview,
            entry.hash,
            entry.source_app,
            entry.language,
            origin.pinned,
            entry.secret.as_str(),
            entry.masked,
            origin.uses,
            entry.size_bytes as i64,
            origin.created_at,
            origin.used_at,
            image_path,
            entry.html,
            entry.rtf,
        ])
    })
    .map_err(db_error)?;
    let id = tx.last_insert_rowid();
    if let Some(body) = searchable(entry) {
        tx.prepare_cached("INSERT INTO entries_fts(rowid, body) VALUES (?1, ?2)")
            .and_then(|mut statement| statement.execute(params![id, body]))
            .map_err(db_error)?;
    }
    Ok(id)
}

/// The words an entry is found by. A secret kept under a mask is found by none.
fn searchable(entry: &NewEntry) -> Option<&str> {
    if entry.masked {
        return None;
    }
    [entry.text.as_str(), entry.preview.as_str()]
        .into_iter()
        .find(|text| !text.is_empty())
}

pub(crate) fn row_to_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<Entry> {
    let kind: String = row.get(1)?;
    let secret: String = row.get(8)?;
    let mut tags: Vec<String> = row
        .get::<_, Option<String>>(16)?
        .map_or_default(|names| names.split(TAG_SEPARATOR).map(str::to_owned).collect());
    tags.sort_by_key(|name| name.to_lowercase());
    Ok(Entry {
        id: row.get(0)?,
        kind: ContentKind::parse(&kind).ok_or_else(|| bad_column(1, "kind", &kind))?,
        text: row.get(TEXT_COLUMN)?,
        preview: row.get(PREVIEW_COLUMN)?,
        hash: row.get(4)?,
        source_app: row.get(5)?,
        language: row.get(6)?,
        pinned: row.get(7)?,
        secret: SecretKind::parse(&secret).ok_or_else(|| bad_column(8, "secret", &secret))?,
        masked: row.get(MASKED_COLUMN)?,
        uses: row.get(10)?,
        size_bytes: row.get::<_, i64>(11)? as u64,
        created_at: row.get(12)?,
        used_at: row.get(13)?,
        image_path: row.get(14)?,
        rich: row.get(15)?,
        tags,
    })
}

/// The name of a picture file without its extension: the hash of the content.
fn blob_stem(relative: &str) -> &str {
    relative.rsplit_once('.').map_or(relative, |(stem, _)| stem)
}

fn dir_size(path: &Path) -> Result<u64> {
    let mut total = 0_u64;
    if !path.is_dir() {
        return Ok(0);
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            total = total.saturating_add(entry.metadata()?.len());
        }
    }
    Ok(total)
}
