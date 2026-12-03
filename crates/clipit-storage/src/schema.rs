//! Schema version and migrations for the history database.
//!
//! Every version of the schema ClipIt ever wrote can be opened: the steps
//! run one after another from the version found in the file, each in its own
//! transaction together with the new version number, so a step that fails
//! leaves the file as it was before it.

use clipit_core::{Error, Result};
use rusqlite::{Connection, Transaction};

/// The version this build reads and writes.
pub const SCHEMA_VERSION: u32 = 2;

type Step = fn(&Transaction<'_>) -> rusqlite::Result<()>;

/// The step at index `n` takes the file from version `n` to `n + 1`.
const STEPS: [Step; SCHEMA_VERSION as usize] = [history, organise];

pub fn migrate(conn: &mut Connection) -> Result<()> {
    migrate_to(conn, SCHEMA_VERSION)
}

/// Brings the file to `target`, which tests use to build a file of an old version.
pub(crate) fn migrate_to(conn: &mut Connection, target: u32) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS meta (
            key TEXT PRIMARY KEY NOT NULL,
            value TEXT NOT NULL
         );",
    )
    .map_err(db_error)?;
    let version = version(conn)?;
    if version > SCHEMA_VERSION {
        return Err(Error::new("newerFile")
            .with("version", version)
            .detail("history database was written by a newer ClipIt"));
    }
    for (index, step) in STEPS
        .iter()
        .enumerate()
        .take(target as usize)
        .skip(version as usize)
    {
        let tx = conn.transaction().map_err(db_error)?;
        step(&tx).map_err(db_error)?;
        tx.execute(
            "INSERT INTO meta(key, value) VALUES('schema_version', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [(index + 1).to_string()],
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
    }
    Ok(())
}

/// The version written in the file; zero for a file that has no tables yet.
pub(crate) fn version(conn: &Connection) -> Result<u32> {
    let text: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get(0),
        )
        .map(Some)
        .or_else(|error| match error {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other),
        })
        .map_err(db_error)?;
    match text {
        None => Ok(0),
        Some(text) => text
            .parse()
            .map_err(|_| Error::new("badFile").detail("schema version is not a number")),
    }
}

/// Version 1: the entries and the index of their words.
fn history(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE entries (
            id INTEGER PRIMARY KEY NOT NULL,
            kind TEXT NOT NULL,
            text TEXT NOT NULL,
            preview TEXT NOT NULL,
            hash TEXT NOT NULL UNIQUE,
            source_app TEXT NOT NULL DEFAULT '',
            language TEXT NOT NULL DEFAULT '',
            pinned INTEGER NOT NULL DEFAULT 0,
            secret TEXT NOT NULL DEFAULT 'none',
            masked INTEGER NOT NULL DEFAULT 0,
            uses INTEGER NOT NULL DEFAULT 0,
            size_bytes INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL,
            used_at INTEGER NOT NULL,
            image_path TEXT
         );
         CREATE INDEX entries_used_at ON entries(pinned DESC, used_at DESC, id DESC);
         CREATE INDEX entries_kind ON entries(kind);
         CREATE VIRTUAL TABLE entries_fts USING fts5(
            preview,
            text,
            content='',
            tokenize='unicode61'
         );",
    )
}

/// Version 2: formatted forms of an entry, tags, snippets, scripts, action
/// chains and the journal of actions; lists in the order of use count and
/// size; an index of words a row can be removed from by its number alone.
fn organise(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "ALTER TABLE entries ADD COLUMN html TEXT NOT NULL DEFAULT '';
         ALTER TABLE entries ADD COLUMN rtf TEXT NOT NULL DEFAULT '';
         DROP INDEX entries_kind;
         CREATE INDEX entries_uses ON entries(pinned DESC, uses DESC, id DESC);
         CREATE INDEX entries_size ON entries(pinned DESC, size_bytes DESC, id DESC);
         CREATE INDEX entries_image ON entries(image_path) WHERE image_path IS NOT NULL;

         DROP TABLE entries_fts;
         CREATE VIRTUAL TABLE entries_fts USING fts5(
            body,
            content='',
            contentless_delete=1,
            tokenize='unicode61 remove_diacritics 2'
         );
         INSERT INTO entries_fts(rowid, body)
            SELECT id, CASE WHEN text = '' THEN preview ELSE text END
            FROM entries
            WHERE masked = 0 AND (text <> '' OR preview <> '');

         CREATE TABLE tags (
            id INTEGER PRIMARY KEY NOT NULL,
            name TEXT NOT NULL,
            key TEXT NOT NULL UNIQUE
         );
         CREATE TABLE entry_tags (
            entry_id INTEGER NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
            tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
            PRIMARY KEY (entry_id, tag_id)
         ) WITHOUT ROWID;
         CREATE INDEX entry_tags_tag ON entry_tags(tag_id);

         CREATE TABLE snippets (
            id INTEGER PRIMARY KEY NOT NULL,
            name TEXT NOT NULL,
            body TEXT NOT NULL,
            tags TEXT NOT NULL DEFAULT '',
            uses INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
         );
         CREATE TABLE scripts (
            id INTEGER PRIMARY KEY NOT NULL,
            name TEXT NOT NULL,
            source TEXT NOT NULL,
            updated_at INTEGER NOT NULL
         );
         CREATE TABLE actions (
            id INTEGER PRIMARY KEY NOT NULL,
            name TEXT NOT NULL,
            steps TEXT NOT NULL,
            updated_at INTEGER NOT NULL
         );
         CREATE TABLE audit (
            id INTEGER PRIMARY KEY NOT NULL,
            at INTEGER NOT NULL,
            kind TEXT NOT NULL,
            content TEXT,
            preview TEXT NOT NULL DEFAULT '',
            app TEXT NOT NULL DEFAULT '',
            size_bytes INTEGER NOT NULL DEFAULT 0,
            secret INTEGER NOT NULL DEFAULT 0,
            count INTEGER NOT NULL DEFAULT 1
         );",
    )
}

fn db_error(error: rusqlite::Error) -> Error {
    Error::new("db").detail(error)
}
